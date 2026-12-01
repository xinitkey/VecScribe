#!/usr/bin/env python3
"""Buffering serial-to-TCP bridge for a Grbl plotter.

Runs on the PC the plotter is plugged into.  Needs only pyserial, so this one
file can be copied there:

    py bridge.py --port COM3 --listen ADDRESS_OF_THIS_PC:7000

A plain bridge is too slow for streaming: the controller's buffer holds 127
bytes, so over a 200 ms link the planner runs dry between refills and the pen
stops mid-stroke.  This bridge keeps its own queue next to the plotter and
feeds it without network delay; "ok" replies are passed through unchanged.
Any client that speaks raw Grbl (calib.py, UGS, ...) works as before.

VecScribe additionally uses lines that are comments for Grbl:
    ;vecscribe:hello           -> "[VECSCRIBE:bridge v=1 rx=<bytes>]" + "ok"
    ;vecscribe:safe=<a>|<b>    -> "ok"; lines to run if the client disappears
    ;vecscribe:flush           -> drops queued lines, then "[VECSCRIBE:flushed]"

After an error, an alarm or a reset the queue is dropped and stays closed until
the client flushes, so nothing runs on top of a failed line.
"""

from __future__ import annotations

import argparse
import logging
import os
import signal
import socket
import subprocess
import sys
import threading
import time
from collections import deque
from contextlib import contextmanager
from typing import Callable, Deque, Iterator, List, Optional

log = logging.getLogger("bridge")

QUEUE_BYTES = 8192        # what the client may have unacknowledged
CONTROLLER_BYTES = 120    # what the controller may have unacknowledged
CLIENT_TIMEOUT = 10.0     # a VecScribe client polls twice a second; silence = gone
REALTIME = b"?!~\x18"


@contextmanager
def keep_awake() -> Iterator[None]:
    """The computer does not fall asleep by itself meanwhile: the plotter would stop.

    A closed lid and the Sleep button still win, and where the system offers
    nothing for this the drawing goes on without it.  VecScribe uses it too; it
    stands here because this file has to work alone.
    """
    if sys.platform == "win32":         # holds for the thread that asks
        import ctypes
        continuous, system_required = 0x80000000, 0x1
        ask = ctypes.windll.kernel32.SetThreadExecutionState
        ask.argtypes, ask.restype = [ctypes.c_uint], ctypes.c_uint
        ask(continuous | system_required)
        try:
            yield
        finally:
            ask(continuous)
        return
    helper = _inhibitor()
    try:
        yield
    finally:
        if helper:
            try:
                os.killpg(helper.pid, signal.SIGTERM)
                helper.wait(5.0)
            except (OSError, subprocess.TimeoutExpired):
                pass


def _inhibitor() -> "Optional[subprocess.Popen[bytes]]":
    """A program that keeps a Mac or a Linux computer awake; it ends with this one at the latest."""
    me = str(os.getpid())
    command = (["/usr/bin/caffeinate", "-i", "-w", me] if sys.platform == "darwin" else
               ["systemd-inhibit", "--what=sleep:idle", "--who=VecScribe", "--why=The plotter is writing",
                "tail", "--pid", me, "-f", "/dev/null"])
    env = dict(os.environ)
    if getattr(sys, "frozen", False):   # the libraries of the packed program are not for others
        for name in ("LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"):
            before = env.pop(name + "_ORIG", None)
            env.pop(name, None)
            if before:
                env[name] = before
    try:
        return subprocess.Popen(command, env=env, start_new_session=True, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        return None


class LineRelay:
    """Protocol logic, independent of sockets and serial ports."""

    def __init__(self, write_serial: Callable[[bytes], None],
                 write_client: Callable[[bytes], None]) -> None:
        self._write_serial = write_serial
        self._write_client = write_client
        self._lock = threading.RLock()
        self._partial = bytearray()
        self._serial_line = bytearray()
        self._queue: Deque[bytes] = deque()
        self._in_flight: Deque[int] = deque()
        self._safe: List[bytes] = []
        self._used = False          # lines ran since the client connected
        self._halted = False        # drop lines until the client flushes
        self._flush_after: Optional[int] = None   # replies due before "flushed"
        self._discarding = False    # replies belong to a client that left
        self.smart = False          # the client introduced itself

    # -- client side ------------------------------------------------------- #
    def client_connected(self) -> None:
        with self._lock:
            self._partial.clear()
            self._queue.clear()
            self._safe = []
            self._used = self._halted = self.smart = False
            self._flush_after = None
            self._discarding = False

    def on_client_data(self, data: bytes) -> None:
        with self._lock:
            for byte in data:
                b = bytes((byte,))
                if b in REALTIME:
                    self._realtime(b)
                elif b in b"\r\n":
                    line = bytes(self._partial)     # like Grbl: CRLF ends two lines
                    self._partial.clear()
                    self._client_line(line)
                else:
                    self._partial.extend(b)
            self._feed()

    def _realtime(self, b: bytes) -> None:
        if b == b"\x18":
            self._queue.clear()
            self._in_flight.clear()
            self._partial.clear()
            self._safe = []         # an emergency stop: nothing may move on its own
        self._write_serial(b)

    def _client_line(self, line: bytes) -> None:
        text = line.strip()
        if text.startswith(b";vecscribe:"):
            return self._control(text[len(b";vecscribe:"):])
        if self._halted:
            return
        self._used = self._used or bool(text)
        self._queue.append(line + b"\n")

    def _control(self, command: bytes) -> None:
        if command == b"hello":
            self.smart = True
            self._write_client(b"[VECSCRIBE:bridge v=1 rx=%d]\r\nok\r\n" % QUEUE_BYTES)
        elif command.startswith(b"safe="):
            self._safe = [part + b"\n" for part in command[5:].split(b"|") if part]
            self._write_client(b"ok\r\n")
        elif command == b"flush":
            self._queue.clear()
            self._halted = False
            self._flush_after = len(self._in_flight)
            self._finish_flush()

    def _finish_flush(self) -> None:
        if self._flush_after == 0:
            self._flush_after = None
            self._write_client(b"[VECSCRIBE:flushed]\r\n")

    def client_lost(self) -> bool:
        """Drop the queue and make the plotter safe; True if it had to act."""
        with self._lock:
            waiting = bool(self._queue) or bool(self._in_flight)
            self._queue.clear()
            self._partial.clear()
            self._discarding = True
            self._flush_after = None
            if not (self._safe and self._used):
                return False
            # a held controller would never reach the safe lines
            self._write_serial(b"~")
            self._halted = False
            self._queue.extend(self._safe)
            self._feed()
            return waiting

    def idle(self) -> bool:
        with self._lock:
            return not self._queue and not self._in_flight

    # -- controller side --------------------------------------------------- #
    def on_serial_data(self, data: bytes) -> None:
        with self._lock:
            self._serial_line.extend(data)
            while True:
                cut = self._serial_line.find(b"\n")
                if cut < 0:
                    break
                line = bytes(self._serial_line[:cut + 1])
                del self._serial_line[:cut + 1]
                self._controller_line(line)
            self._feed()

    def _controller_line(self, line: bytes) -> None:
        text = line.strip().lower()
        if text.startswith((b"ok", b"error")):
            if self._in_flight:
                self._in_flight.popleft()
            if self._flush_after:
                self._flush_after -= 1
            if text.startswith(b"error"):
                self._halt()
        elif text.startswith((b"alarm", b"grbl ")):
            self._halt()
            if text.startswith(b"grbl "):
                self._in_flight.clear()
                self._flush_after = 0 if self._flush_after is not None else None
        if not self._discarding:
            self._write_client(line)
        self._finish_flush()

    def _halt(self) -> None:
        self._queue.clear()
        if self.smart and not self._discarding:
            self._halted = True

    def _feed(self) -> None:
        while self._queue:
            line = self._queue[0]
            if self._in_flight and sum(self._in_flight) + len(line) > CONTROLLER_BYTES:
                return
            self._queue.popleft()
            self._in_flight.append(len(line))
            self._write_serial(line)


class BridgeServer:
    """One serial port, one client at a time."""

    def __init__(self, ser, host: str, port: int) -> None:
        self._serial = ser
        self._address = (host, port)
        self._client: Optional[socket.socket] = None
        self._client_lock = threading.Lock()
        self._last_data = 0.0
        self.relay = LineRelay(self._to_serial, self._to_client)

    def _to_serial(self, data: bytes) -> None:
        self._serial.write(data)

    def _to_client(self, data: bytes) -> None:
        client = self._client
        if client is not None:
            try:
                client.sendall(data)
            except OSError:
                pass    # the reading side notices and cleans up

    def _serial_loop(self) -> None:
        while True:
            data = self._serial.read(1)
            waiting = self._serial.in_waiting
            if waiting:
                data += self._serial.read(waiting)
            if data:
                self.relay.on_serial_data(data)

    def serve_forever(self) -> None:
        threading.Thread(target=self._guarded_serial_loop, daemon=True).start()
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as srv:
            if sys.platform != "win32":
                srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            srv.bind(self._address)
            srv.listen(4)
            log.info("listening on %s:%d", *self._address)
            while True:
                client, peer = srv.accept()
                threading.Thread(target=self._serve, args=(client, peer), daemon=True).start()

    def _guarded_serial_loop(self) -> None:
        try:
            self._serial_loop()
        except Exception:
            log.exception("serial port lost; restart the bridge")
            os._exit(1)

    def _serve(self, client: socket.socket, peer) -> None:
        if not self._client_lock.acquire(blocking=False):
            log.warning("refused %s:%d, another client is connected", *peer)
            try:
                client.sendall(b"[VECSCRIBE:busy]\r\n")
            except OSError:
                pass
            client.close()
            return
        try:
            log.info("client %s:%d connected", *peer)
            client.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            client.settimeout(1.0)
            self.relay.client_connected()
            self._client = client
            with keep_awake():
                self._read_client(client)
        finally:
            self._client = None
            client.close()
            if self.relay.client_lost():
                log.warning("client lost while drawing: queue dropped, pen raised")
            self._wait_idle(60.0)
            log.info("client %s:%d disconnected", *peer)
            self._client_lock.release()

    def _read_client(self, client: socket.socket) -> None:
        last = time.monotonic()
        while True:
            try:
                data = client.recv(4096)
            except socket.timeout:
                if self.relay.smart and time.monotonic() - last > CLIENT_TIMEOUT:
                    log.warning("no data from the client for %.0f s", CLIENT_TIMEOUT)
                    return
                continue
            except OSError:
                return
            if not data:
                return
            last = time.monotonic()
            self.relay.on_client_data(data)

    def _wait_idle(self, limit: float) -> None:
        deadline = time.monotonic() + limit
        while time.monotonic() < deadline and not self.relay.idle():
            time.sleep(0.1)


def open_serial(port: str, baudrate: int):
    import serial
    ser = serial.Serial()
    ser.port, ser.baudrate = port, baudrate
    ser.timeout, ser.write_timeout = 0.1, 5.0
    ser.dtr = ser.rts = False     # raising them would reset the ESP32
    ser.open()
    return ser


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--port", required=True, help="serial port, e.g. COM3")
    parser.add_argument("--baud", type=int, default=115200)
    parser.add_argument("--listen", default="127.0.0.1:7000", help="address:port to listen on")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(message)s")
    host, _, port = args.listen.rpartition(":")
    try:
        ser = open_serial(args.port, args.baud)
    except Exception as e:
        log.error("cannot open %s: %s (is the factory software closed?)", args.port, e)
        return 1
    try:
        BridgeServer(ser, host or "127.0.0.1", int(port)).serve_forever()
    except KeyboardInterrupt:
        return 0
    finally:
        ser.close()


if __name__ == "__main__":
    sys.exit(main())

"""Byte transports: serial port, raw TCP bridge, simulators.

``open_transport`` is the only place that knows the URL schemes:
``COM3`` / ``/dev/...`` (serial), ``socket://host:port`` (a serial port exposed
over TCP), ``demo`` (simulator in slow motion), ``mock`` (instant simulator).
"""

from __future__ import annotations

import errno
import select
import socket
from typing import Optional, Protocol, Tuple
from urllib.parse import urlsplit

READ_TIMEOUT = 0.1
WRITE_TIMEOUT = 5.0


class TransportError(OSError):
    """The link could not be opened; ``code`` is set for the common reasons."""

    def __init__(self, message: str, code: Optional[str] = None) -> None:
        super().__init__(message)
        self.code = code


class Transport(Protocol):
    is_open: bool

    def read(self, size: int = 4096) -> bytes: ...
    def write(self, data: bytes) -> int: ...
    def close(self) -> None: ...


class SerialTransport:
    """pyserial port that returns bytes as soon as they arrive.

    ``Serial.read(1024)`` waits out its whole timeout for 1024 bytes, which
    delays every "ok" by up to 100 ms and starves the planner.
    """

    def __init__(self, port: str, baudrate: int, hold_reset_lines: bool) -> None:
        import serial
        ser = serial.Serial()
        ser.port = port
        ser.baudrate = baudrate
        ser.timeout = READ_TIMEOUT
        ser.write_timeout = WRITE_TIMEOUT
        if hold_reset_lines:
            # DTR/RTS drive the ESP32's reset and boot pins; raising them would
            # restart the board and lose the machine zero
            ser.dtr = False
            ser.rts = False
        ser.open()
        self._ser = ser

    @property
    def is_open(self) -> bool:
        return self._ser.is_open

    def read(self, size: int = 4096) -> bytes:
        first = self._ser.read(1)
        if not first:
            return b""
        waiting = min(self._ser.in_waiting, size - 1)
        return first + (self._ser.read(waiting) if waiting else b"")

    def write(self, data: bytes) -> int:
        return self._ser.write(data) or 0

    def unblock(self) -> None:
        for call in (self._ser.cancel_write, self._ser.reset_output_buffer):
            try:
                call()
            except Exception:       # whatever this driver cannot do
                pass

    def close(self) -> None:
        self._ser.close()


class TcpTransport:
    """Raw TCP stream, as served by ``vecscribe.bridge`` or any serial-to-TCP tool."""

    def __init__(self, host: str, port: int, timeout: float = 5.0) -> None:
        self._sock = socket.create_connection((host, port), timeout=timeout)
        self._sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE, 1)
        self._sock.settimeout(WRITE_TIMEOUT)
        self.is_open = True

    def read(self, size: int = 4096) -> bytes:
        ready, _, _ = select.select([self._sock], [], [], READ_TIMEOUT)
        if not ready:
            return b""
        data = self._sock.recv(size)
        if not data:
            raise ConnectionError("the bridge closed the connection")
        return data

    def write(self, data: bytes) -> int:
        self._sock.sendall(data)
        return len(data)

    def close(self) -> None:
        self.is_open = False
        try:
            self._sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self._sock.close()


def is_network_url(port: str) -> bool:
    return port.lower().startswith(("socket://", "tcp://"))


def is_simulator(port: str) -> bool:
    return port.lower() in ("mock", "demo")


def parse_tcp_url(url: str) -> Tuple[str, int]:
    parts = urlsplit(url)
    try:
        host, port = parts.hostname, parts.port
    except ValueError as e:
        raise TransportError(f"bad address {url!r}: {e}") from None
    if not host or not port:
        raise TransportError(f"bad address {url!r}: expected socket://host:port")
    return host, port


def _serial_reason(e: Exception) -> Optional[str]:
    # on Windows pyserial keeps only the text of the original exception
    if getattr(e, "errno", None) in (errno.EACCES, errno.EBUSY) or "PermissionError" in str(e):
        return "port_busy"
    if getattr(e, "errno", None) == errno.ENOENT or "FileNotFoundError" in str(e):
        return "port_missing"
    return None


def open_transport(port: str, baudrate: int = 115200,
                   hold_reset_lines: bool = False) -> Transport:
    """Open any supported port name; raises ``TransportError`` with the reason."""
    if is_simulator(port):
        from .simulator import GrblSimulator
        return GrblSimulator(speed=10.0 if port.lower() == "demo" else None)
    try:
        if is_network_url(port):
            return TcpTransport(*parse_tcp_url(port))
        return SerialTransport(port, baudrate, hold_reset_lines)
    except TransportError:
        raise
    except ImportError:
        raise TransportError("pyserial is not installed") from None
    except (OSError, ValueError) as e:  # SerialException is an OSError
        raise TransportError(f"cannot open {port}: {e}",
                             None if is_network_url(port) else _serial_reason(e)) from e

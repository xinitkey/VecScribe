"""A transport plus a reader thread that hands over complete lines."""

from __future__ import annotations

import threading
import time
from typing import Callable, Optional

from .transport import Transport, open_transport

_MAX_LINE = 4096    # more than this without a line end is boot noise


class Link:
    """``on_line`` and ``on_lost`` are called from the reader thread."""

    def __init__(self, on_line: Callable[[str], None], on_lost: Callable[[str], None]) -> None:
        self._on_line = on_line
        self._on_lost = on_lost
        self._transport: Optional[Transport] = None
        self._alive = threading.Event()
        self._write_lock = threading.Lock()
        self._lost_lock = threading.Lock()
        self._thread: Optional[threading.Thread] = None
        self.last_rx = 0.0      # monotonic time of the last received byte

    @property
    def is_open(self) -> bool:
        return self._alive.is_set()

    @property
    def transport(self) -> Optional[Transport]:
        return self._transport

    def open(self, url: str, baudrate: int) -> None:
        """Raises TransportError with the reason."""
        self._transport = open_transport(url, baudrate, hold_reset_lines=True)
        self.last_rx = time.monotonic()
        self._alive.set()
        self._thread = threading.Thread(target=self._read_loop, args=(self._transport,),
                                        name="plotter-reader", daemon=True)
        self._thread.start()

    def close(self) -> None:
        self._alive.clear()
        if self._thread and self._thread is not threading.current_thread():
            self._thread.join(2.0)
        if self._transport:
            self._transport.close()
        self._transport = None

    def write(self, data: bytes) -> bool:
        transport = self._transport
        if transport is None or not self.is_open:
            return False
        try:
            with self._write_lock:
                transport.write(data)
            return True
        except Exception as e:      # any transport error means the link is gone
            self._lost(f"write failed: {e}")
            return False

    def write_now(self, data: bytes) -> bool:
        """Real-time bytes, which do not wait for a write that hangs."""
        transport = self._transport
        if transport is None or not self.is_open:
            return False
        mine = self._write_lock.acquire(timeout=0.05)
        try:
            transport.write(data)
            return True
        except Exception as e:
            self._lost(f"write failed: {e}")
            return False
        finally:
            if mine:
                self._write_lock.release()

    def unblock(self) -> None:
        """Give up a write that hangs and drop what it has not sent."""
        unblock = getattr(self._transport, "unblock", None)
        if unblock:
            unblock()

    def _read_loop(self, transport: Transport) -> None:
        pending = b""
        while self.is_open:
            try:
                data = transport.read()
            except Exception as e:
                self._lost(f"read failed: {e}")
                return
            if not data:
                continue
            self.last_rx = time.monotonic()
            *lines, pending = (pending + data).replace(b"\r", b"\n").split(b"\n")
            for raw in lines:
                line = raw.decode("utf-8", "replace").strip()
                if line:
                    self._on_line(line)
            if len(pending) > _MAX_LINE:
                pending = b""

    def _lost(self, reason: str) -> None:
        with self._lost_lock:       # reader and writer may both notice
            if not self.is_open:
                return
            self._alive.clear()
        if self._transport:
            self._transport.close()
        self._on_lost(reason)

"""Pen commands."""

from __future__ import annotations

from typing import List

from ..profile import PenConfig, PenMechanism


def fmt(value: float) -> str:
    """Shortest decimal text with 0.01 mm resolution (a step is 0.0125 mm)."""
    text = f"{value:.2f}".rstrip("0").rstrip(".")
    return "0" if text in ("-0", "") else text


def pen_move(pen: PenConfig, down: bool) -> List[str]:
    """Move the pen and wait for it, so the next XY move starts with it settled."""
    if pen.mechanism is PenMechanism.Z:
        out = [f"G1Z{fmt(pen.z_down if down else pen.z_up)}F{pen.z_feed:.0f}"]
    else:
        out = [f"M3S{pen.s_down if down else pen.s_up}"]
    delay = pen.delay_down if down else pen.delay_up
    if delay > 0:
        out.append(f"G4P{fmt(delay)}")
    return out


def safe_finish(pen: PenConfig, home: bool = True) -> List[str]:
    """Leave the machine safe from any state: pen off the paper, then origin.

    M5 comes last: on a spindle-driven pen it drops the signal to S0, which may
    be the *down* position, so the pen must not cross the sheet after it, and
    without ``home`` it must not come at all while the pen is above the sheet.
    """
    falls = pen.mechanism is PenMechanism.SPINDLE and pen.s_down < pen.s_up
    return ["G90", *pen_move(pen, down=False), *(["G0X0Y0"] if home else []), *([] if falls and not home else ["M5"]), "G4P0.01"]

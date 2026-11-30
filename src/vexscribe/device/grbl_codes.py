"""Plain-language Grbl error and alarm codes."""

from __future__ import annotations

import re

ERRORS = {
    1: "expected a command letter", 2: "bad number format", 3: "invalid $ statement",
    5: "homing is disabled ($22=0)", 8: "not possible while the machine is moving",
    9: "locked: the machine is in alarm or jogging", 11: "line too long",
    15: "the jog target exceeds the travel", 20: "unsupported command",
    22: "feed rate is not set", 24: "two commands need axis words",
    31: "no axis words", 33: "invalid motion target", 60: "soft limit",
}
ALARMS = {
    1: "hard limit triggered", 2: "target is outside the travel",
    3: "reset while moving, the position is lost", 4: "probe failed", 5: "probe failed",
    6: "homing failed: reset", 7: "homing failed: door", 8: "homing failed: switch stuck",
    9: "homing failed: switch not found",
}
_CODE = re.compile(r"^(error|alarm):\s*(\d+)", re.IGNORECASE)


def explain(line: str) -> str:
    """"error:9" -> "error:9 (locked: ...)"; other text is returned as is."""
    m = _CODE.match(line)
    if not m:
        return line
    table = ERRORS if m.group(1).lower() == "error" else ALARMS
    meaning = table.get(int(m.group(2)))
    return f"{line} ({meaning})" if meaning else line

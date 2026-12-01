"""Machine profile: every machine-specific number lives here.

The profile is plain data (frozen dataclasses) that the other layers read:
geometry uses ``axes`` and the travel, the g-code generator uses ``pen`` and
``motion``, the transport uses ``link``.  Calibration results are saved to
``~/.vecscribe/profile.json`` (or under ``VECSCRIBE_HOME``).
"""

from __future__ import annotations

import dataclasses
import json
import math
import os
import shutil
import threading
from dataclasses import dataclass, field
from enum import Enum
from pathlib import Path
from typing import Any, Dict, Optional, Tuple, Type, TypeVar

T = TypeVar("T")


class ProfileError(ValueError):
    """The profile data is inconsistent or out of range."""


class PenMechanism(str, Enum):
    Z = "z"                # G1 Z<mm>
    SPINDLE = "spindle"    # M3 S<value>


class Direction(str, Enum):
    """Where the pen goes as seen on the sheet (top edge up)."""
    RIGHT = "right"
    LEFT = "left"
    UP = "up"
    DOWN = "down"

    @property
    def vector(self) -> "tuple[float, float]":
        """Unit vector in page space (x right, y down)."""
        return {"right": (1.0, 0.0), "left": (-1.0, 0.0),
                "up": (0.0, -1.0), "down": (0.0, 1.0)}[self.value]

    @property
    def horizontal(self) -> bool:
        return self in (Direction.RIGHT, Direction.LEFT)


class Corner(str, Enum):
    """Sheet corner the carriage is parked at; the job's zero point."""
    TOP_LEFT = "top-left"
    TOP_RIGHT = "top-right"
    BOTTOM_LEFT = "bottom-left"
    BOTTOM_RIGHT = "bottom-right"


def _require(ok: bool, message: str) -> None:
    if not ok:
        raise ProfileError(message)


def _require_finite(obj: Any) -> None:
    for f in dataclasses.fields(obj):
        v = getattr(obj, f.name)
        if isinstance(v, float) and not math.isfinite(v):
            raise ProfileError(f"{f.name} must be a finite number")


@dataclass(frozen=True)
class PenConfig:
    mechanism: PenMechanism = PenMechanism.Z
    z_up: float = 0.0
    z_down: float = 2.0
    z_feed: float = 500.0      # mm/min, the speed the pen was tested at
    z_limit: float = 10.0      # |Z| never exceeds this
    s_up: int = 0
    s_down: int = 25
    s_max: int = 25            # $30
    delay_up: float = 0.2      # s, dwell after the pen moved
    delay_down: float = 0.2
    calibrated: bool = False

    def __post_init__(self) -> None:
        _require_finite(self)
        _require(0 < self.z_limit <= 50, "z_limit must be within 0..50 mm")
        for name in ("z_up", "z_down"):
            _require(abs(getattr(self, name)) <= self.z_limit,
                     f"{name} must be within +-{self.z_limit:g} mm")
        _require(0 < self.z_feed <= 8000, "z_feed must be within 1..8000 mm/min")
        _require(0 < self.s_max <= 1000, "s_max must be within 1..1000")
        for name in ("s_up", "s_down"):
            _require(0 <= getattr(self, name) <= self.s_max,
                     f"{name} must be within 0..{self.s_max}")
        for name in ("delay_up", "delay_down"):
            _require(0 <= getattr(self, name) <= 5, f"{name} must be within 0..5 s")
        up, down = ((self.z_up, self.z_down) if self.mechanism is PenMechanism.Z
                    else (self.s_up, self.s_down))
        _require(up != down, "pen-up and pen-down positions must differ")


@dataclass(frozen=True)
class AxesConfig:
    corner: Corner = Corner.TOP_LEFT
    x_dir: Direction = Direction.RIGHT   # where the pen goes on machine X+
    y_dir: Direction = Direction.DOWN    # where the pen goes on machine Y+
    calibrated: bool = False

    def __post_init__(self) -> None:
        _require(self.x_dir.horizontal != self.y_dir.horizontal,
                 "X+ and Y+ must move along different sheet edges")


@dataclass(frozen=True)
class MotionConfig:
    draw_feed: float = 2000.0    # mm/min with the pen down
    travel_feed: float = 4000.0  # mm/min with the pen up
    max_feed: float = 5000.0     # $110 / $111
    max_accel: float = 3000.0    # mm/s^2, only used for time estimates
    simplify: float = 0.04       # mm, Ramer-Douglas-Peucker tolerance
    join: float = 0.12           # mm, strokes whose ends are closer are joined

    def __post_init__(self) -> None:
        _require_finite(self)
        _require(0 < self.max_feed <= 20000, "max_feed must be within 1..20000 mm/min")
        _require(0 < self.max_accel, "max_accel must be positive")
        for name in ("draw_feed", "travel_feed"):
            _require(0 < getattr(self, name) <= self.max_feed,
                     f"{name} must be within 1..{self.max_feed:g} mm/min")
        for name in ("simplify", "join"):
            _require(0 <= getattr(self, name) <= 1, f"{name} must be within 0..1 mm")


@dataclass(frozen=True)
class LinkConfig:
    port: str = ""            # COM3, /dev/cu.usbserial-*, socket://host:7000
    baudrate: int = 115200
    rx_budget: int = 100      # unacknowledged bytes allowed in flight

    def __post_init__(self) -> None:
        _require(self.baudrate > 0, "baudrate must be positive")
        _require(32 <= self.rx_budget <= 65536, "rx_budget must be within 32..65536")


@dataclass(frozen=True)
class MachineProfile:
    """Safe defaults for an unknown Grbl pen plotter; calibration fills in the rest."""
    name: str = "Pen plotter"
    travel_x: float = 300.0
    travel_y: float = 300.0
    pen: PenConfig = field(default_factory=PenConfig)
    axes: AxesConfig = field(default_factory=AxesConfig)
    motion: MotionConfig = field(default_factory=MotionConfig)
    link: LinkConfig = field(default_factory=LinkConfig)
    # found on the first connect, so they can be put back for other software
    original_g54: Optional[list] = None
    original_idle_delay: Optional[int] = None    # $1
    hold_motors: bool = False       # $1=255 while connected, the original otherwise
    go_home: bool = True            # after a sheet; else the raised pen stays where it ended

    def __post_init__(self) -> None:
        _require_finite(self)
        for name in ("travel_x", "travel_y"):
            _require(0 < getattr(self, name) <= 2000, f"{name} must be within 1..2000 mm")

    def to_dict(self) -> Dict[str, Any]:
        return _to_plain(self)

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "MachineProfile":
        return _from_plain(cls, data)

    def patched(self, patch: Dict[str, Any]) -> "MachineProfile":
        """A copy with (nested) values replaced; validates the result."""
        return _from_plain(MachineProfile, _merge(self.to_dict(), patch))


# 0.3.10 refuses a whole file for a field it does not know: what it lacks is written once it was changed
_LATER = ("go_home",)
_NESTED = {"pen": PenConfig, "axes": AxesConfig, "motion": MotionConfig, "link": LinkConfig}
_ENUMS = {"mechanism": PenMechanism, "corner": Corner, "x_dir": Direction, "y_dir": Direction}


def _to_plain(obj: Any) -> Any:
    if dataclasses.is_dataclass(obj):
        return {f.name: _to_plain(getattr(obj, f.name)) for f in dataclasses.fields(obj)}
    return obj.value if isinstance(obj, Enum) else obj


def _split(cls: type, data: Dict[str, Any]) -> Tuple[Dict[str, Any], Dict[str, Any]]:
    """The fields of cls, and those it does not have: of a newer version."""
    names = {f.name for f in dataclasses.fields(cls)}
    known: Dict[str, Any] = {}
    unknown: Dict[str, Any] = {}
    for name, value in data.items():
        if name not in names:
            unknown[name] = value
        elif name in _NESTED and isinstance(value, dict):
            known[name], more = _split(_NESTED[name], value)
            if more:
                unknown[name] = more
        else:
            known[name] = value
    return known, unknown


def _merge(base: Dict[str, Any], patch: Dict[str, Any]) -> Dict[str, Any]:
    out = dict(base)
    for k, v in patch.items():
        out[k] = _merge(out[k], v) if isinstance(v, dict) and isinstance(out.get(k), dict) else v
    return out


def _coerce(name: str, value: Any, default: Any) -> Any:
    try:
        if name in _ENUMS:
            return _ENUMS[name](value)
        if isinstance(default, bool):
            if not isinstance(value, bool):
                raise ValueError("expected true or false")
            return value
        if isinstance(default, int):
            return int(value)
        if isinstance(default, float):
            return float(value)
        if isinstance(default, str):
            return str(value)
        return value
    except (TypeError, ValueError) as e:
        raise ProfileError(f"bad value for {name}: {value!r} ({e})") from None


def _from_plain(cls: Type[T], data: Dict[str, Any]) -> T:
    if not isinstance(data, dict):
        raise ProfileError(f"{cls.__name__}: expected an object")
    defaults = cls()
    known = {f.name for f in dataclasses.fields(cls)}
    unknown = set(data) - known
    if unknown:
        raise ProfileError(f"unknown profile fields: {', '.join(sorted(unknown))}")
    kwargs = {}
    for name, value in data.items():
        nested = _NESTED.get(name)
        kwargs[name] = (_from_plain(nested, value) if nested
                        else _coerce(name, value, getattr(defaults, name)))
    return cls(**kwargs)


_home_lock = threading.Lock()


def home_dir() -> Path:
    """Where the profile and the user's own fonts live."""
    home = os.environ.get("VECSCRIBE_HOME")
    return Path(home) if home else _own_home(Path.home())


def _own_home(user: Path) -> Path:
    """``~/.vecscribe``; the first time with what PlotScribe, the former name, kept.

    A calibration must not be lost, so until the copy is complete the old folder is used.
    """
    home, former = user / ".vecscribe", user / ".plotscribe"
    with _home_lock:
        if home.exists() or not former.is_dir():
            return home
        part = user / ".vecscribe.part"
        try:
            shutil.rmtree(part, ignore_errors=True)
            shutil.copytree(former, part)
            os.replace(part, home)
        except OSError:
            return former
    return home


class ProfileStore:
    """Loads and saves the profile; safe to call from several threads."""

    def __init__(self, path: Optional[Path] = None) -> None:
        self.path = Path(path) if path else home_dir() / "profile.json"
        self._lock = threading.Lock()
        self._profile: Optional[MachineProfile] = None
        self._unknown: Dict[str, Any] = {}      # of a newer version: goes back into the file as it was

    def get(self) -> MachineProfile:
        with self._lock:
            if self._profile is None:
                self._profile = self._read()
            return self._profile

    def update(self, patch: Dict[str, Any]) -> MachineProfile:
        with self._lock:
            current = self._profile or self._read()
            self._profile = current.patched(patch)
            self._write(self._profile)
            return self._profile

    def _read(self) -> MachineProfile:
        try:
            data = json.loads(self.path.read_text("utf-8"))
        except FileNotFoundError:
            return MachineProfile()
        except json.JSONDecodeError as e:
            raise ProfileError(f"{self.path} is not valid JSON: {e}") from None
        if isinstance(data, dict):
            data, self._unknown = _split(MachineProfile, data)
        return MachineProfile.from_dict(data)

    def _write(self, profile: MachineProfile) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        tmp = self.path.with_suffix(".json.part")
        plain, fresh = profile.to_dict(), MachineProfile()
        for name in _LATER:
            if plain[name] == getattr(fresh, name):
                del plain[name]
        plain = _merge(plain, self._unknown)
        tmp.write_text(json.dumps(plain, ensure_ascii=False, indent=2) + "\n", "utf-8")
        os.replace(tmp, self.path)

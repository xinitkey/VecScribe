"""Sheet strokes -> checked program (no I/O)."""

from __future__ import annotations

from dataclasses import dataclass
from typing import List, Sequence

from .device.job import JobPart
from .gcode.check import InkStroke, ProgramReport, pen_up_lines, require_safe, trace_program
from .gcode.program import build_program
from .geometry import Orientation, Stroke, prepare_strokes, travel_envelope
from .profile import MachineProfile


@dataclass(frozen=True)
class Program:
    gcode: str
    report: ProgramReport


def make_program(strokes: Sequence[Stroke], width: float, height: float, profile: MachineProfile,
                 optimize: bool = True) -> Program:
    """Generate, then verify: nothing that fails the check is ever returned."""
    orientation = Orientation(profile, width, height)
    ready = prepare_strokes(orientation.strokes_to_machine(strokes), profile.motion.simplify,
                            profile.motion.join if optimize else 0.0, optimize)
    gcode = build_program(ready, profile)
    return Program(gcode, require_safe(gcode, profile, orientation.reach))


def program_to_sheet(gcode: str, width: float, height: float,
                     profile: MachineProfile) -> List[InkStroke]:
    """What the program will really draw, back in sheet coordinates."""
    o = Orientation(profile, width, height)
    return [InkStroke(s.first, s.last, [o.to_page(x, y) for x, y in s.points])
            for s in trace_program(gcode, profile, o.travel)]


def rest_of_sheet(strokes: Sequence[Stroke], width: float, height: float,
                  profile: MachineProfile) -> Program:
    """The strokes not drawn yet, with whatever pen, speeds and axes the profile has now.

    They come from a program, so they are neither reordered nor simplified again.
    """
    orientation = Orientation(profile, width, height)
    gcode = build_program(orientation.strokes_to_machine(strokes), profile)
    return Program(gcode, require_safe(gcode, profile, orientation.reach))


def job_part(gcode: str, report: ProgramReport, profile: MachineProfile) -> JobPart:
    envelope = travel_envelope(profile.axes, profile.travel_x, profile.travel_y)
    return JobPart(gcode, pen_up_lines(gcode, profile, envelope),
                   [s.last for s in trace_program(gcode, profile, envelope)], round(report.seconds))

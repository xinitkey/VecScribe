"""Safety rules.

The plotter has no homing and no limits, so software is the only thing between
a wrong coordinate and a crashed carriage.  Every movement goes through here.
"""

from __future__ import annotations

import math
from typing import Any, Dict, List, Optional

from ..gcode.check import ProgramReport, require_safe
from ..gcode.pen import fmt, pen_move, safe_finish
from ..gcode.program import PROLOGUE
from ..geometry.orientation import Envelope, Orientation, jog_vector, travel_envelope
from ..profile import Direction, MachineProfile, PenMechanism, ProfileStore
from .grbl import ControllerError, GrblController

MAX_JOG_XY = 50.0
MAX_JOG_Z = 2.0
MAX_AXIS_TEST = 60.0        # from the middle of the sheet
AXIS_TEST_FEED = 1000.0     # mm/min: slow enough to see it and hit the stop button
FRAME_FEED = 1000.0         # mm/min
FRAME_STEP = 20.0           # mm of the outline the controller knows ahead: that much runs after a cancel
COMMAND_TIMEOUT = 30.0      # a long travel may run before the reply
ALWAYS_ON = 255             # $1: the motors are never released
USUAL_IDLE_DELAY = 25       # $1 of Grbl out of the box


class NotReadyError(RuntimeError):
    """A safety precondition is missing; ``code`` is stable for the UI."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


class PlotterGuard:
    def __init__(self, controller: GrblController, store: ProfileStore, simulated: bool) -> None:
        self._c = controller
        self._store = store
        self._simulated = simulated
        self._origin_resets: Optional[int] = None   # reset counter when zero was set
        self._z_resets: Optional[int] = None        # ... when the pen height was set
        self.holding = False                        # the motors, until ``let_go``
        self._learn()

    @property
    def profile(self) -> MachineProfile:
        return self._store.get()

    # -- readiness --------------------------------------------------------- #
    @property
    def origin_set(self) -> bool:
        """Not after a stop either, whose reset the board may not have reported yet."""
        return not self._c.halted and self._origin_resets is not None and self._origin_resets == self._c.reset_count

    @property
    def height_known(self) -> bool:
        return (self.profile.pen.mechanism is not PenMechanism.Z
                or (self._z_resets is not None and self._z_resets == self._c.reset_count))

    def forget_origin(self) -> None:
        self._origin_resets = None

    def readiness(self) -> Dict[str, bool]:
        return {"pen": self.profile.pen.calibrated or self._simulated,
                "axes": self.profile.axes.calibrated or self._simulated,
                "origin": self.origin_set and self.height_known}

    def _require_unlocked(self) -> None:
        if self._c.halted:
            raise NotReadyError("stopped", "stopped: press Unlock first")
        state = self._c.state.get("state", "Idle")
        if state == "Alarm":
            raise NotReadyError("alarm", "the controller is in alarm: unlock it first")
        if state in ("Hold", "Door"):
            raise NotReadyError("hold", "the machine is paused")

    def require_still(self) -> None:
        """Refuse in alarm or hold; otherwise wait for a move to finish."""
        if not self._c.halted and self._c.state.get("state") in ("Alarm", "Hold", "Door"):
            self._c.refresh()           # it may be over
        self._require_unlocked()
        moving = not self._c.wait_idle()
        self._require_unlocked()
        if moving:
            raise NotReadyError("moving", "the machine is still moving or does not answer")

    def require_ready(self) -> None:
        self.require_still()
        missing = [k for k, ok in self.readiness().items() if not ok]
        messages = {"pen": "calibrate the pen heights first",
                    "axes": "calibrate the axis directions first",
                    "origin": "park the carriage at the sheet corner and set the zero first"}
        if missing:
            raise NotReadyError(missing[0], messages[missing[0]])
        wpos = self._c.state.get("wpos")
        if wpos and not self.travel.contains(wpos[0], wpos[1], tol=2.0):
            raise NotReadyError("position", f"the carriage is at X{wpos[0]:g} Y{wpos[1]:g}, "
                                            f"outside {self.travel}: set the zero again")

    @property
    def travel(self) -> Envelope:
        p = self.profile
        return travel_envelope(p.axes, p.travel_x, p.travel_y)

    # -- programs ---------------------------------------------------------- #
    def authorize(self, gcode: str) -> ProgramReport:
        """Raise unless this exact program may run on this machine right now."""
        self.require_ready()
        return require_safe(gcode, self.profile, self.travel)

    def finish_lines(self, home: bool = True) -> List[str]:
        return safe_finish(self.profile.pen, home)

    def give_up_lines(self) -> List[str]:
        """End a cancelled job.  Without a zero nobody knows the way home: only lift the pen."""
        if self.origin_set:
            return self.finish_lines(self.profile.go_home)
        return ["G90", *pen_move(self.profile.pen, down=False)] if self.height_known else []

    def arm_bridge(self, armed: bool) -> None:
        """Tell a buffering bridge how to lift the pen if this client vanishes."""
        if self._c.bridge_rx:
            lines = "|".join(["G90", *pen_move(self.profile.pen, down=False)]) if armed else ""
            self._c.run(f";vecscribe:safe={lines}")

    def frame_program(self, width: float, height: float) -> str:
        """Trace the sheet's reachable outline with the pen up, to check the alignment."""
        o = Orientation(self.profile, width, height)
        x0, y0, x1, y1 = o.reach_page
        feed = min(self.profile.motion.travel_feed, FRAME_FEED)   # time to hit the stop button
        moves: List[str] = []
        here, area = self._c.state.get("wpos"), self.travel
        if here:                # it may be a little outside, where nothing may go
            here = (min(max(here[0], area.x_min), area.x_max), min(max(here[1], area.y_min), area.y_max))
        for corner in ((x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)):
            x, y = o.to_machine(*corner)
            parts = max(1, math.ceil(math.dist(here, (x, y)) / FRAME_STEP)) if here else 1
            for k in range(1, parts + 1):       # a dwell lets nothing in before the move is over
                at = (here[0] + (x - here[0]) * k / parts, here[1] + (y - here[1]) * k / parts) if k < parts else (x, y)
                moves += [f"G1X{fmt(at[0])}Y{fmt(at[1])}F{feed:.0f}", "G4P0.01"]
            here = (x, y)
        return "\n".join([*PROLOGUE, *pen_move(self.profile.pen, down=False), *moves,
                          *self.finish_lines()]) + "\n"

    # -- manual control ---------------------------------------------------- #
    def _run(self, *lines: str) -> None:
        for line in lines:
            self._c.run(line, timeout=COMMAND_TIMEOUT)

    def jog(self, dx: float, dy: float, dz: float) -> None:
        self._require_unlocked()
        if not (abs(dx) <= MAX_JOG_XY and abs(dy) <= MAX_JOG_XY and abs(dz) <= MAX_JOG_Z):
            raise NotReadyError("jog", f"one jog may move {MAX_JOG_XY:g} mm in X/Y "
                                       f"and {MAX_JOG_Z:g} mm in Z")
        wpos = self._c.state.get("wpos")
        limit = self.profile.pen.z_limit
        if dz and wpos and abs(wpos[2] + dz) > limit and abs(wpos[2] + dz) > abs(wpos[2]):
            raise NotReadyError("jog", f"Z stays within +-{limit:g} mm")
        feed = self.profile.pen.z_feed if dz else min(self.profile.motion.travel_feed, 2000.0)
        words = "".join(f"{a}{fmt(d)}" for a, d in (("X", dx), ("Y", dy), ("Z", dz)) if d)
        if words:
            self._run(f"$J=G21G91{words}F{feed:.0f}")

    def jog_page(self, direction: str, distance: float) -> None:
        """Jog as seen on the sheet (needs calibrated axes)."""
        if not self.readiness()["axes"]:
            raise NotReadyError("axes", "calibrate the axis directions first")
        dx, dy = jog_vector(self.profile.axes, Direction(direction), distance)
        self.jog(dx, dy, 0.0)

    def axis_test(self, dx: float, dy: float) -> None:
        """Calibration: one slow move along one machine axis.

        The carriage is in the middle of the sheet, because nobody knows yet
        which way it will go.  A pen whose height is known is raised first.
        """
        self.require_still()
        if not (abs(dx) <= MAX_AXIS_TEST and abs(dy) <= MAX_AXIS_TEST) or bool(dx) == bool(dy):
            raise NotReadyError("jog", f"a test moves one axis by at most {MAX_AXIS_TEST:g} mm")
        if self.profile.pen.calibrated and self.height_known:
            self._run("G21", "G90", "G54", *pen_move(self.profile.pen, down=False))
        word = f"X{fmt(dx)}" if dx else f"Y{fmt(dy)}"
        self._run(f"$J=G21G91{word}F{AXIS_TEST_FEED:.0f}")

    def position(self) -> Dict[str, float]:
        """Where the carriage stands, once it does.

        Two answers with the same ``resets`` can be compared; a reset in between
        may have lost steps.
        """
        self.require_still()
        mpos = self._c.state.get("mpos")
        if not mpos:
            raise NotReadyError("moving", "the machine does not report its position")
        return {"x": mpos[0], "y": mpos[1], "resets": self._c.reset_count}

    def pen(self, down: bool) -> None:
        self.require_still()
        if not self.height_known:
            raise NotReadyError("height", "set the pen height (Z = 0) or the zero first")
        self._run("G21", "G90", *pen_move(self.profile.pen, down))

    def pen_probe(self, mechanism: str, value: float) -> None:
        """Calibration: move the pen to a raw value, within hard limits."""
        self.require_still()
        pen = self.profile.pen
        if not math.isfinite(value):
            raise NotReadyError("jog", "not a number")
        if PenMechanism(mechanism) is PenMechanism.Z:
            if abs(value) > pen.z_limit:
                raise NotReadyError("jog", f"Z stays within +-{pen.z_limit:g} mm")
            self._run("G21", "G90", "G54", f"G1Z{fmt(value)}F{min(pen.z_feed, 500.0):.0f}")
        else:
            s = int(round(value))
            if not 0 <= s <= pen.s_max:
                raise NotReadyError("jog", f"S stays within 0..{pen.s_max}")
            self._run(f"M3S{s}")

    def pen_off(self) -> None:
        self._run("M5")

    def zero(self) -> None:
        """The carriage is parked at the sheet corner with the pen raised.

        X and Y go to G54.  The height goes to G92, which the controller forgets
        when it restarts: without power the spring lifts the pen, so a height
        kept in flash would be wrong the next day and press the pen into the paper.
        """
        self.require_still()
        pen = self.profile.pen
        self._run("G21", "G54", "G10L20P1X0Y0")
        if pen.mechanism is PenMechanism.Z:
            self._set_height(pen.z_up)
        self._refresh_offsets()
        self._origin_resets = self._c.reset_count

    def zero_z(self) -> None:
        """Calibration: call the pen's present height Z0."""
        self.require_still()
        self._run("G21", "G54")
        self._set_height(0.0)
        self._refresh_offsets()

    def pen_is_up(self) -> None:
        """Calibration: the pen is raised now, so this is the profile's "up".

        Unlike ``zero_z`` the heights in the profile stay true while the person
        looks for the writing height, also when they give up half-way.
        """
        self.require_still()
        pen = self.profile.pen
        if pen.mechanism is PenMechanism.Z:
            self._run("G21", "G54")
            self._set_height(pen.z_up)
            self._refresh_offsets()

    def _set_height(self, z: float) -> None:
        self._run(f"G92Z{fmt(z)}")
        self._z_resets = self._c.reset_count

    def go_to_origin(self) -> None:
        self.require_ready()
        self._run("G21", "G90", "G54", *pen_move(self.profile.pen, down=False), "G0X0Y0")

    def restore_g54(self) -> None:
        saved = self.profile.original_g54
        if not saved:
            raise NotReadyError("g54", "the original G54 was never recorded")
        self._origin_resets = self._z_resets = None
        self._run("G92.1", "G10L2P1" + "".join(f"{a}{v:.3f}" for a, v in zip("XYZ", saved)))
        self._refresh_offsets()

    def _refresh_offsets(self) -> None:
        self._run("$#")
        g54 = self._c.offsets.get("G54")
        mpos = self._c.state.get("mpos")
        if g54 and mpos:    # do not wait for the next status report that carries WCO
            g92 = self._c.offsets.get("G92", [0.0, 0.0, 0.0])
            wco = [a + b for a, b in zip(g54, g92)]
            self._c.state.update(
                wco=wco, wpos=[round(m - w, 3) for m, w in zip(mpos, wco)])

    def unlock(self) -> None:
        self._origin_resets = self._z_resets = None
        self._c.unlock()

    # -- motors -------------------------------------------------------------- #
    # With the usual 25 ms a spring-loaded pen pops up as soon as it stops, with
    # 255 the motors stay warm for as long as the plotter has power.  The setting
    # lives in the controller, so it is switched on and off with the connection.
    def hold_motors(self) -> None:
        """Right after connecting: as the person chose; not when it has to wait."""
        c, p = self._c, self.profile
        now = c.settings.get(1)
        if self._simulated or now is None:
            return
        if not p.hold_motors and now == ALWAYS_ON and (p.original_idle_delay or ALWAYS_ON) < ALWAYS_ON:
            p = self._store.update({"hold_motors": True})       # an earlier version wrote it for good
        if not p.hold_motors:
            return
        self.holding = True
        if now != ALWAYS_ON and c.state.get("state") in ("Idle", "Alarm"):
            try:
                self._write_delay(ALWAYS_ON)
            except ControllerError:
                pass                    # the page still offers it

    def keep_motors_on(self) -> None:
        """Hold the motors between moves from now on, until ``let_go``."""
        self.require_still()
        if not self._simulated:
            self._store.update({"hold_motors": True})
            self.holding = True
        if self._c.settings.get(1) != ALWAYS_ON:
            self._write_delay(ALWAYS_ON)

    def free_motors(self) -> None:
        """Back to releasing them after every move."""
        self.require_still()
        self._write_delay(self._idle_delay)
        if not self._simulated:
            self._store.update({"hold_motors": False})
        self.holding = False

    def let_go(self) -> bool:
        """Before disconnecting: the old setting, motors off.  False if they may still be on."""
        if not self.holding:
            return True
        try:
            self._c.power_down(f"$1={self._idle_delay}")
        except ControllerError:
            return False
        self.holding = False
        return True

    @property
    def _idle_delay(self) -> int:
        original = self.profile.original_idle_delay
        return USUAL_IDLE_DELAY if original is None or original >= ALWAYS_ON else original

    def _write_delay(self, value: int) -> None:
        self._run(f"$1={value}", "$$")

    @property
    def motors(self) -> str:
        """"released" after each move, "held" until disconnecting, or "always" on."""
        if self._c.settings.get(1, ALWAYS_ON) < ALWAYS_ON:
            return "released"
        return "held" if self.holding or self._simulated else "always"

    def _learn(self) -> None:
        """Remember what other software relies on; take limits from a new machine."""
        if self._simulated:
            return
        patch: Dict[str, Any] = {}
        c, p = self._c, self.profile
        if p.original_g54 is None and "G54" in c.offsets:
            patch["original_g54"] = c.offsets["G54"]
        if p.original_idle_delay is None and 1 in c.settings:
            patch["original_idle_delay"] = int(c.settings[1])
        if not p.pen.calibrated and not p.axes.calibrated:
            feeds = [c.settings[k] for k in (110, 111) if c.settings.get(k, 0) > 0]
            if feeds and min(feeds) >= p.motion.travel_feed and min(feeds) <= 20000:
                patch["motion"] = {"max_feed": min(feeds)}
            if 1 <= c.settings.get(30, 0) <= 1000:
                s_max = int(c.settings[30])
                patch["pen"] = {"s_max": s_max, "s_down": min(p.pen.s_down, s_max)}
        if patch:
            self._store.update(patch)

    def status(self) -> Dict[str, Any]:
        return {"readiness": self.readiness(), "bridge": bool(self._c.bridge_rx),
                "version": self._c.version, "stopped": self._c.halted,
                "simulated": self._simulated,
                "motors": self.motors}

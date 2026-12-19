"""Asks the Python version and the Rust one the same random questions about the machine layer.

    python fuzz_machine.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM is the example `answer` of vecscribe-machine.  Everything has to be equal, floats to the last bit.
"""

import json
import math
import random
import subprocess
import sys
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 2000, int(sys.argv[4]) if len(sys.argv) > 4 else 1
sys.path.insert(0, str(ROOT / "src"))

from vecscribe.gcode.check import UnsafeProgramError, check_program, clean_lines, pen_up_lines, trace_program  # noqa: E402
from vecscribe.gcode.pen import fmt                                                                             # noqa: E402
from vecscribe.geometry import OutOfBoundsError, travel_envelope                                                # noqa: E402
from vecscribe.geometry.strokes import join_strokes, order_strokes, simplify                                    # noqa: E402
from vecscribe.plotting import make_program, program_to_sheet, rest_of_sheet                                    # noqa: E402
from vecscribe.profile import MachineProfile, ProfileError                                                      # noqa: E402

rnd = random.Random(SEED)


def pick(*values):
    return rnd.choice(values)


def number(lo, hi):
    return pick(rnd.uniform(lo, hi), round(rnd.uniform(lo, hi), pick(0, 1, 2, 3)), float(rnd.randint(math.floor(lo), math.ceil(hi))))


# ---- questions --------------------------------------------------------------------------------------------- #
def profile(wild):
    out = {}
    if rnd.random() < 0.6:
        pen = out["pen"] = {}
        if rnd.random() < 0.3:
            pen["mechanism"] = "spindle"
        for name, lo, hi in (("z_up", -11, 11), ("z_down", -11, 11), ("z_feed", -100, 9000), ("z_limit", 0, 60), ("delay_up", -0.1, 5.5), ("delay_down", 0, 5.2)):
            if rnd.random() < 0.3:
                pen[name] = number(lo, hi)
        for name in ("s_up", "s_down", "s_max"):
            if rnd.random() < 0.3:
                pen[name] = pick(rnd.randint(-1, 40), rnd.randint(0, 1100), rnd.uniform(0, 30))
    if rnd.random() < 0.6:
        out["axes"] = {}
        for name, values in (("corner", ("top-left", "top-right", "bottom-left", "bottom-right")), ("x_dir", ("left", "right", "up", "down")), ("y_dir", ("left", "right", "up", "down"))):
            if rnd.random() < 0.7:
                out["axes"][name] = pick(*values)
    if rnd.random() < 0.5:
        motion = out["motion"] = {}
        for name, lo, hi in (("draw_feed", 0, 6000), ("travel_feed", 0, 6000), ("max_feed", 100, 21000), ("max_accel", 1, 4000), ("simplify", 0, 1.1), ("join", 0, 1.1)):
            if rnd.random() < 0.3:
                motion[name] = number(lo, hi)
    for name in ("travel_x", "travel_y"):
        if rnd.random() < 0.2:
            out[name] = number(-10, 2100)
    if rnd.random() < 0.2:
        out["go_home"] = pick(True, False)
    if wild and rnd.random() < 0.5:
        where = pick(out, *[v for v in out.values() if isinstance(v, dict)])
        name = pick(*where) if where and rnd.random() < 0.7 else pick("nonsense", "port", "link", "name", "hold_motors", "original_g54", "original_idle_delay", "calibrated")
        where[name] = pick("1.5", " 2 ", "x", "", True, False, None, 3, 2.75, -1, 1e308, "inf", "nan", "1e3", [], {}, [1, 2.5, 3], "top-left", "spindle", {"port": "COM3"}, {"baudrate": 9600.7}, {"x": 1})
    return out


def good_profile():
    while True:
        p = profile(False)
        try:
            MachineProfile().patched(p)
            return p
        except ProfileError:
            pass


WORDS = ["G0", "G1", "G01", "G4", "G21", "G90", "G20", "G91", "G28", "G2", "G92", "G53", "G54", "G17", "G94", "M3", "M5", "M8", "M30", "M03", "X", "Y", "Z", "F", "S", "P", "N1", "T1", "$H", "!", "~", "?", "(a)", "(", ")",
         ";", "%", " ", "\t", "\x1c", "\xa0", "g1", "x5", "é", "٣", "ß", "/", "E5", "I1", "J2"]


def value():
    return pick(str(rnd.randint(0, 300)), f"{rnd.uniform(-5, 305):.2f}", f"{rnd.uniform(0, 300):.4f}", ".5", "5.", "+1", "-0", "-0.02", "300.02", "300.021", "0", "", ".", "1e3", "--1", "9" * rnd.randint(1, 90), str(rnd.randint(0, 9000)), "0.0000001", "2.000001", "2.0000001")


def line():
    kind = rnd.random()
    if kind < 0.35:
        return f"G{pick(0, 1)}X{rnd.uniform(0, 300):.2f}Y{rnd.uniform(0, 300):.2f}" + pick("", "F1000", "F5000")
    if kind < 0.5:
        return f"G1Z{pick(0, 2, 2.5, -1, 10, 11)}F{pick(500, 8000, 8001, 1)}"
    if kind < 0.58:
        return pick("M3S5", "M3S20", "M3S25", "S0", "M5", "M3", "S26", "M3S0")
    if kind < 0.64:
        return f"G4P{pick('0.2', '0', '10', '10.1', '', '-1')}"
    if kind < 0.75:
        return f"X{value()}" + pick("", f"Y{value()}")
    return "".join(pick(*WORDS) + pick("", "", value()) for _ in range(rnd.randint(0, 6)))


def gcode():
    head = pick("G21\nG90\nG1Z0F500\n", "G21\nG90\nM3S5\n", "G21G90\n", "")
    ends = pick("\n", "\n", "\n", "\r\n", "\r", "\x0b", " ")
    return head + ends.join(line() for _ in range(rnd.randint(0, 30))) + pick("\nG1Z0F500\n", "\nM3S5\n", "")


def strokes(width, height, many=40, off=0.0):
    out = []
    for _ in range(rnd.randint(0, many)):
        kind, s = rnd.random(), [(number(-off, width + off), number(-off, height + off))]
        for _ in range(rnd.randint(0, 25)):
            step = pick(0.0, 0.004, 0.05, 1.0, 10.0)
            x, y = s[-1][0] + rnd.uniform(-step, step), s[-1][1] + (0.0 if kind < 0.2 else rnd.uniform(-step, step))
            s.append((min(max(x, -off), width + off), min(max(y, -off), height + off)))
        if out and out[-1] and rnd.random() < 0.3:
            s[0] = out[-1][-1]
        out.append(s)
    return out


def question(n):
    kind = n % 5
    if kind == 0:
        return {"ask": "profile", "profile": profile(True)}
    if kind == 1:
        return {"ask": "check", "profile": good_profile(), "gcode": gcode()}
    if kind == 2:
        w, h = pick((165.0, 205.0), (210.0, 297.0), (40.5, 60.25), (number(1, 400), number(1, 400)))
        p = good_profile()
        area = (min(w, p.get("travel_x", 300)), min(h, p.get("travel_y", 300))) if rnd.random() < 0.8 else (w, h)
        return {"ask": "program", "profile": p, "width": w, "height": h, "optimize": rnd.random() < 0.7, "rest": rnd.random() < 0.25,
                "strokes": strokes(*area, off=pick(0.0, 0.0, 0.04, 0.06))}
    if kind == 3:
        grid = pick(1, 8, 0.5)      # points on a grid have many equal distances
        found = strokes(*pick((20, 20), (300, 300), (8, 200)))
        if rnd.random() < 0.4:
            found = [[(round(x / grid) * grid, round(y / grid) * grid) for x, y in s] for s in found]
        return {"ask": "strokes", "strokes": found, "simplify": pick(0, 0.04, 0.5, 3.0), "join": pick(0, 0.12, 2.0), "x": number(-50, 300), "y": number(-50, 300)}
    return {"ask": "numbers", "value": pick(rnd.uniform(-400, 400), rnd.randint(-80000, 80000) / 200, rnd.randint(-8000, 8000) / 64, rnd.uniform(-1, 1) * 10 ** rnd.randint(-9, 9), rnd.randint(-9000, 9000) / 2)}


# ---- the answers of Python ----------------------------------------------------------------------------------- #
def report(r):
    return {"lines": r.lines, "strokes": r.strokes, "draw_mm": r.draw_mm, "travel_mm": r.travel_mm, "seconds": r.seconds, "bounds": r.bounds, "violations": r.violations}


def answer(q):
    try:
        p = MachineProfile().patched(q.get("profile", {}))
    except ProfileError as e:
        return {"refused": str(e)}
    if q["ask"] == "profile":
        return p.to_dict()
    if q["ask"] == "check":
        area = travel_envelope(p.axes, p.travel_x, p.travel_y)
        return {"report": report(check_program(q["gcode"], p, area)), "lines": clean_lines(q["gcode"]), "up": pen_up_lines(q["gcode"], p, area),
                "ink": [[s.first, s.last, s.points] for s in trace_program(q["gcode"], p, area)]}
    if q["ask"] == "program":
        try:
            made = rest_of_sheet(q["strokes"], q["width"], q["height"], p) if q["rest"] else make_program(q["strokes"], q["width"], q["height"], p, q["optimize"])
        except OutOfBoundsError as e:
            return {"out_of_bounds": str(e)}
        except UnsafeProgramError as e:
            return {"unsafe": str(e)}
        return {"gcode": made.gcode, "report": report(made.report), "ink": [s.points for s in program_to_sheet(made.gcode, q["width"], q["height"], p)]}
    if q["ask"] == "strokes":
        simple = [simplify(s, q["simplify"]) for s in q["strokes"]]
        ordered = order_strokes(simple, (q["x"], q["y"]))
        return {"simple": simple, "ordered": ordered, "joined": join_strokes(ordered, q["join"])}
    v = q["value"]
    return [fmt(v), f"{v:.0f}", f"{v:g}", round(v, 3), round(v, 2)]


def nonsense_as_text(patch):
    """Something that is neither text nor a number where there has to be text, or no list of numbers for G54, or no number for $1."""
    link = patch.get("link")
    texts = [patch.get("name", ""), link.get("port", "") if isinstance(link, dict) else ""]
    g54, idle = patch.get("original_g54"), patch.get("original_idle_delay")
    return (any(isinstance(t, bool) or not isinstance(t, (str, int, float)) for t in texts)
            or not (g54 is None or isinstance(g54, list)) or not (idle is None or isinstance(idle, int) and not isinstance(idle, bool)))


def main():
    questions = [question(n) for n in range(COUNT)]
    sent = "".join(json.dumps(q, ensure_ascii=False) + "\n" for q in questions)
    ran = subprocess.run([PROGRAM], input=sent.encode("utf-8"), capture_output=True)
    got = ran.stdout.decode("utf-8").split("\n")[:-1]
    if ran.returncode or len(got) != COUNT:
        print(ran.stderr.decode("utf-8")[-2000:])
        sys.exit(f"the program ended with {ran.returncode} after {len(got)} of {COUNT} answers: {json.dumps(questions[min(len(got), COUNT - 1)], ensure_ascii=False)[:1500]}")
    counts, wrong, kinds = {}, 0, {}
    for q, line_ in zip(questions, got):
        a, b = json.loads(json.dumps(answer(q))), json.loads(line_)
        outcome = next((k for k in ("refused", "unsafe", "out_of_bounds") if isinstance(a, dict) and k in a), "answered")
        counts[q["ask"], outcome] = counts.get((q["ask"], outcome), 0) + 1
        if q["ask"] == "profile" and nonsense_as_text(q["profile"]):      # Python makes text of it, Rust refuses it
            outcome, a = "refused", {"refused": ""}
        same = (isinstance(b, dict) and "refused" in b) if outcome == "refused" else a == b        # why a profile is refused is worded differently
        if not same:
            wrong += 1
            kinds[q["ask"]] = kinds.get(q["ask"], 0) + 1
            if wrong <= 8:
                print("DIFFERENT", json.dumps(q, ensure_ascii=False)[:700], "\n  python", json.dumps(a, ensure_ascii=False)[:700], "\n  rust  ", json.dumps(b, ensure_ascii=False)[:700])
    print(f"{COUNT} questions, {wrong} different {kinds}:", ", ".join(f"{k[0]} {k[1]} {n}" for k, n in sorted(counts.items())))
    sys.exit(wrong > 0)


main()

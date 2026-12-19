"""Holds the same random sessions with the Grbl controller of the Python version and of Rust, each on its own
instant simulated board, and compares what every step gave, what the board executed and what the controller knows.

    python fuzz_grbl.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/grbl_answers.  Status reports are left out: how many there are depends on
time.  Differences go to fuzz_grbl.differ.jsonl.
"""

import json
import random
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 200, int(sys.argv[4]) if len(sys.argv) > 4 else 1
sys.path.insert(0, str(ROOT / "src"))

LINES = ["G21", "G90", "G0X10Y10", "G1X20.5Y-3F2000", "G1Z2F500", "G1Z0", "G4P0.2", "G10L2P1X5Y5", "G92Z0",
         "M3S100", "M5", "$J=G21G91X20F2000", "$1=255", "$1=25", "$$", "$#", "$G", "$X", "G2X1Y1", "Q5", "$H",
         "G1X1Y1 (note)", "G0Z5"]
REPLIES = ["error:20", "error:9", "ALARM:1", "ok"]


def program(r):
    out = []
    for _ in range(r.randint(1, 120)):
        c = r.random()
        if c < 0.7:
            out.append(f"G1X{r.uniform(0, 150):.2f}Y{r.uniform(0, 200):.2f}F{r.choice([1000, 2000, 3000])}")
        elif c < 0.8:
            out.append(r.choice(["G1Z0F500", "G1Z3F500", "G4P0.1", "M3S20", "M5"]))
        elif c < 0.85:
            out.append("; a comment")
        else:
            out.append(r.choice(LINES))
    if r.random() < 0.05:
        out.append("G1X1Y1" + "0" * 120)
    return "\n".join(out) + r.choice(["\n", "", "\r\n"])


def question(n):
    r = random.Random(f"{SEED}-{n}")
    steps = []
    for _ in range(r.randint(1, 12)):
        c = r.random()
        if c < 0.35:
            steps.append(["run", r.choice(LINES)])
        elif c < 0.6:
            steps.append(["stream", program(r), r.choice([None, None, 30, 127])])
        elif c < 0.72:
            steps.append(["fail_on", r.choice(LINES).replace(" (note)", "").upper(), r.choice(REPLIES)])
        elif c < 0.8:
            steps.append(["stop"])
        elif c < 0.9:
            steps.append(["unlock"])
        elif c < 0.95:
            steps.append(["power_down", r.choice(["$1=25", "$1=255"])])
        else:
            # a held board acknowledges nothing: a stream would wait for ever, in both versions
            steps += [["hold"], ["resume"]]
    return {"steps": steps}


def answer(q):
    from vecscribe.device.grbl import ControllerError, GrblController
    grbl = GrblController()
    try:
        grbl.connect("mock")
    except ControllerError as e:
        return {"refused": str(e)}
    board = grbl.link.transport
    said = []
    for step in q["steps"]:
        kind = step[0]
        try:
            if kind == "run":
                grbl.run(step[1], timeout=2.0)
                said.append("ok")
            elif kind == "stream":
                r = grbl.stream(step[1], budget=step[2])
                said.append([r.sent, r.total, r.cancelled, r.paused, r.error])
            elif kind == "fail_on":
                board.fail_on[step[1]] = step[2]
                said.append(None)
            elif kind == "stop":
                grbl.emergency_stop()
                said.append(None)
            elif kind == "unlock":
                grbl.unlock()
                said.append("ok")
            elif kind == "power_down":
                grbl.power_down(step[1])
                said.append("ok")
            else:
                getattr(grbl, kind)()
                said.append(None)
        except ControllerError as e:
            said.append({"error": str(e)})
    out = {"said": said, "lines": list(board.received_lines), "version": grbl.version,
           "settings": sorted([k, v] for k, v in grbl.settings.items()), "offsets": sorted([k, v] for k, v in grbl.offsets.items()),
           "halted": grbl.halted}
    grbl.close()
    return out


def main():
    questions = [question(n) for n in range(COUNT)]
    with ThreadPoolExecutor(8) as pool:
        theirs = list(pool.map(answer, questions))
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q) + "\n" for q in questions), capture_output=True, text=True, check=True)
    ours = [json.loads(line) for line in run.stdout.splitlines()]
    differ = [{"n": n, "question": q, "python": a, "rust": b} for n, (q, a, b) in enumerate(zip(questions, theirs, ours)) if a != b]
    print(f"{len(questions)} sessions ({sum(len(a.get('lines', [])) for a in theirs)} lines executed): {len(differ)} differ")
    Path(__file__).with_name("fuzz_grbl.differ.jsonl").write_text("".join(json.dumps(d) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()

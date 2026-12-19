"""Holds the same random conversations with the simulated board of the Python version and of Rust, and compares
every byte it says and what it did.

    python fuzz_board.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/board_answers.  Lines of G-code as VecScribe sends them and as nobody would:
motions, offsets, dwells, jogs, settings, real-time bytes, comments, CRLF, too much at once, errors and alarms asked
for, silence, resets and power cycles, with simulated time.  Differences go to fuzz_board.differ.jsonl.
"""

import json
import random
import subprocess
import sys
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 500, int(sys.argv[4]) if len(sys.argv) > 4 else 1
sys.path.insert(0, str(ROOT / "src"))

LINES = ["G21", "G90", "G91", "G94", "G17", "G0X10Y10", "G1X20.5Y-3F2000", "G1Z2F500", "G1Z0", "G4P0.2", "G4P1",
         "G10L2P1X5Y5", "G10L20P1X0Y0", "G92Z0", "G92X1Y2Z3", "G92.1", "M3S100", "M5", "M3", "S500", "X5Y5",
         "$J=G21G91X20F2000", "$J=G91Y-5F500", "$J=G21G91F100", "$1=255", "$1=25", "$110=4000", "$$", "$#", "$G", "$I",
         "$X", "$H", "$N", "G1X1Y1(comment)", "G0 X 3 Y 4 ;rest", "g1x2y2f300", "G2X1Y1", "G1X1..5", "Q5", ")@", "$",
         ")$", "G1X1Y1)", "(open G1X1", "G1X-0.125Y.5", "G1X1e3", "", "G0Z5\r", "G1X10Y10Z-1S20M3F1500"]
REPLIES = ["error:20", "error:9", "ALARM:1", "ALARM:3", "ok", "[MSG:Pgm End]"]


def question(n):
    r = random.Random(f"{SEED}-{n}")
    steps, now = [], 0.0
    speed = r.choice([None, None, 1.0, 10.0, 100.0, 1000.0])
    for _ in range(r.randint(1, 40)):
        c = r.random()
        if c < 0.45:
            text = r.choice(LINES) + r.choice(["\n", "\n", "\r\n", "\r", ""])
            if r.random() < 0.1:
                text = "".join(r.choice(LINES) + "\n" for _ in range(r.randint(5, 20)))
            if r.random() < 0.05:
                text += r.choice(["?", "!", "~", "\x18", "\xe9", "\x85"])
            steps.append(["write", text.encode("latin-1").hex()])
        elif c < 0.65:
            steps.append(["read", r.choice([4096, 4096, 1, 7, 64])])
        elif c < 0.8:
            now += r.choice([0.0, 0.01, 0.1, 0.5, 2.0, 10.0])
            steps.append(["time", now])
        elif c < 0.87:
            steps.append(["write", r.choice([b"?", b"!", b"~", b"\x18", b"?!", b"!?~"]).hex()])
        elif c < 0.92:
            steps.append(["fail_on", r.choice(LINES).upper().replace(" ", ""), r.choice(REPLIES)])
        elif c < 0.95:
            steps.append(["silent", r.random() < 0.5])
        else:
            steps.append(["power"])
    steps.append(["read", 4096])
    return {"speed": speed, "steps": steps}


def answer(q):
    from vecscribe.device.simulator import GrblSimulator
    now = [0.0]
    board = GrblSimulator(q["speed"], clock=lambda: now[0])
    board._wake.wait = lambda *a: None          # nothing waits here: the time is the conversation's
    read = []
    for step in q["steps"]:
        kind = step[0]
        if kind == "write":
            board.write(bytes.fromhex(step[1]))
        elif kind == "read":
            read.append(board.read(step[1]).hex())
        elif kind == "time":
            now[0] = step[1]
        elif kind == "fail_on":
            board.fail_on[step[1]] = step[2]
        elif kind == "silent":
            board.silent = step[1]
        else:
            board.power_cycle()
    return {"read": read, "lines": board.received_lines, "lost": board.lost_bytes, "max_rx": board.max_rx_used,
            "trace": [list(t) for t in board.trace], "settings": [[k, v] for k, v in board.settings.items()],
            "mpos": list(board.mpos), "g54": list(board.g54), "motors": board.motors_on}


def main():
    questions = [question(n) for n in range(COUNT)]
    theirs = [answer(q) for q in questions]
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q) + "\n" for q in questions), capture_output=True, text=True, check=True)
    ours = [json.loads(line) for line in run.stdout.splitlines()]
    differ = [{"n": n, "question": q, "python": a, "rust": b} for n, (q, a, b) in enumerate(zip(questions, theirs, ours)) if a != b]
    said = sum(len(bytes.fromhex(h)) for a in theirs for h in a["read"])
    print(f"{len(questions)} conversations ({said} bytes said, {sum(len(a['lines']) for a in theirs)} lines executed): {len(differ)} differ")
    Path(__file__).with_name("fuzz_board.differ.jsonl").write_text("".join(json.dumps(d) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()

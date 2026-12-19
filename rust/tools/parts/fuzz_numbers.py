import random, builtins, decimal, sys
from multiprocessing import Pool
from decimal import Decimal
from common import *
from vecscribe.document import spreadsheet as S
R = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 16)
PIECES = ["0","0","#","#","?",",",".",".","%","E+00","e-0","E+","/","\"шт.\"","\" \"","\"a;b\"","\\x","\\","_)","_","*-","*","[Red]","[$₽-419]","[$€]","[$-409]","[h]","[mm]","[ss]","[","]","yyyy","yy","y","mmmm","mmm","mm","m","M","dd","ddd","dddd","d","D","hh","h","H","ss","s","ss.00","s.0","AM/PM","am/pm","A/P","a/p","General","general","GENERAL","Standard","@",";",";"," ","  ","г","Г","ч","с","С","ſ","ᲁ","ᲃ","\n","x","-","+","(",")","é","İ","Σ","₽","\u00a0"]
def fmt():
    return "".join(R.choice(PIECES) for _ in range(R.randint(0, 9)))
def number_format():
    whole = R.choice(["0","#","#,##0","# ##0","0,000","000","#,#","?","#0","0 0","##"])
    part = R.choice(["","."+"0"*R.randint(0,12),"."+"#"*R.randint(0,12),".0#","."+R.choice("0#?")*R.randint(1,30),".00?","."])
    head = R.choice(["","","-","\"№ \"","[$₽-419]","[Red]","x","\\$"])
    tail = R.choice(["","","%"," %","\" шт.\"","_)","\"м\"","E+00","/"])
    one = head + whole + part + tail
    return R.choice([one, one, one + ";" + R.choice(["(" + one + ")", "-" + one, one, "\"минус\"", ""]), one + ";" + one + ";" + R.choice(["\"нет\"", "0", "-", ""]), one + ";;"])
def date_format():
    return "".join(R.choice(["dd",".","mm",".","yyyy"," ","hh",":","mm",":","ss","d","m","yy","mmm","mmmm","ddd","h","[h]","[mm]","[ss]","ss.00","AM/PM","\"г.\"","/","-",","," ","s"]) for _ in range(R.randint(1, 7)))
def digits(n): return "".join(R.choice("0123456789") for _ in range(n))
def value():
    k = R.random()
    if k < .25: return R.choice(["", "-"]) + digits(R.randint(1, 6)) + R.choice(["", "." + digits(R.randint(0, 6))])
    if k < .4: return f"{R.uniform(0, 60000):.{R.randint(0, 10)}f}"
    if k < .5: return R.choice(["", "-", "+"]) + digits(R.randint(1, 25)) + "." + digits(R.randint(0, 40))
    if k < .6: return R.choice(["", "-"]) + digits(R.randint(1, 3)) + R.choice(["e", "E"]) + R.choice(["", "-", "+"]) + str(R.choice([R.randint(0, 30), R.randint(0, 400), 299, 300, 19, 20, 21, 999999, 1000000, 1000026, 1000027, 1000058, 10**18, 10**19, 2*10**18]))
    if k < .7: return R.choice(["0", "-0", "0.0", "0e5", "0e-30", "-0.000", "0.5", "1", "-1", "0.125", "0.375", "2.5", "3.5", "-2.5", "0.05", "0.005", "9.995", "99.95", "999999999999999999.5", "99999999999999999999", "99999999999999999999.5", "9999999999999999999999999999.5", "1e20", "1e15", "999999999999999", "1e-6", "1e-7", "1e300", "9.999999999999999999999999999e299", "9.9999999999999999999999999999e299", "2958465.99999", "2958466", "2958465", "1461.5", "59", "60", "61", "0.0000115740740740741", "-0.0000001", "1e-9", "1.0e-10", "1e-1000000", "-1e-1000030", "1e999999", "1e1000000"])
    if k < .8: return R.choice(["NaN", "nan", "-NaN", "sNaN", "Infinity", "-inf", "INF", "1_000", "_1", "1__0", "1_", " 12 ", "\u00a012\u2003", "\x1f5\x1c", "٣٤", "１２", "𝟏", "1 000", "1,5", "abc", "", ".", "e5", "1e", "+", "--1", "1.2.3", "0x10", "²", "1e+", "١٫٥", "\x00", "nan123", "Infinityx"])
    return R.choice(["", "-"]) + R.choice(["0.", "", "1"]) + digits(R.randint(0, 70)) + R.choice(["", "e" + str(R.randint(-80, 80))])

def oracle(q, patched):
    S.str = (lambda v: format(v, "f") if isinstance(v, Decimal) else builtins.str(v)) if patched else builtins.str
    try:
        return S.format_number(q["text"], q["format"], q["since_1904"])
    except decimal.InvalidOperation: return {"refused": "sheet_unreadable", "message": "a number has too many figures for its format"}
    except decimal.Overflow: return "OVERFLOW"
    except OverflowError: return {"refused": "sheet_unreadable", "message": "a day is after the year 9999"}
def py(q): return oracle(q, True), oracle(q, False)
if __name__ == "__main__":
    qs = []
    for _ in range(60000): qs.append({"part": "number", "text": value(), "format": number_format(), "since_1904": R.random() < .1})
    for _ in range(30000): qs.append({"part": "number", "text": value(), "format": fmt(), "since_1904": R.random() < .2})
    for _ in range(25000): qs.append({"part": "number", "text": R.choice([value(), f"{R.uniform(-10, 2958470):.{R.randint(0,12)}f}", f"{R.uniform(0, 3):.8f}"]), "format": date_format(), "since_1904": R.random() < .3})
    for v, f in [("1", "0." + "0" * n) for n in (58, 59, 60, 61, 1000026, 1000027, 2000054, 2000055)] + [("0", "0." + "0" * 1000030), ("1e-2000000", "0." + "0" * 100), ("9." + "9" * 60, "0." + "0" * 59), ("1", "#," * 50000 + "0")]:
        qs.append({"part": "number", "text": v, "format": f, "since_1904": False})
    for t in ["1e1000000", "-5e999999999", "1e999999999999999999"]: qs.append({"part": "number", "text": t, "format": "0.00", "since_1904": False})
    with Pool() as pool: both = pool.map(py, qs, chunksize=200)
    wants = [b[0] for b in both]
    gots = run("numbers", qs)
    expected = [i for i, w in enumerate(wants) if w == "OVERFLOW"]
    for i in expected: wants[i] = qs[i]["text"]
    bad = [(q, w, g) for q, w, g in zip(qs, wants, gots) if w != g]
    print(f"numbers: {len(qs)} questions, {len(bad)} differ from Python with plain decimals; Python crashed with decimal.Overflow on {len(expected)} (Rust: the text)")
    for q, w, g in bad[:15]: print("  Q", ascii(q["text"])[:80], ascii(q["format"])[:80], q["since_1904"]); print("    python", ascii(w)[:200]); print("    rust  ", ascii(g)[:200])
    raw = [i for i, (q, b, g) in enumerate(zip(qs, both, gots)) if b[1] != g and b[1] != "OVERFLOW"]
    print("differ from Python as it is (str of Decimal with an exponent):", len(raw), "; refused by Rust:", sum(isinstance(g, dict) for g in gots), "of them crashes of Python:", sum(isinstance(w, dict) for w in wants))
    for i in raw[:6]: print("  ", ascii(qs[i]["text"])[:40], ascii(qs[i]["format"])[:40], "python", ascii(both[i][1])[:60], "rust", ascii(gots[i])[:60])
    kinds = {}
    for i in raw: kinds["E" in str(both[i][1]) or "e" in str(both[i][1])] = kinds.get("E" in str(both[i][1]) or "e" in str(both[i][1]), 0) + 1
    print("   with an exponent in Python's answer:", kinds)

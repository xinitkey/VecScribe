import random, sys
from multiprocessing import Pool
from common import *
import numpy as np
from vecscribe.document import qr
from vecscribe.document.model import DocumentError
R = random.Random(13)

def rows(code): return ["".join("#" if v else "." for v in row) for row in code]
def refusal(e): return {"refused": e.code, "values": e.values, "message": str(e)}
def strokes(ss): return [[bits(v) for p in s for v in p] for s in ss]
def py(q):
    try:
        if q["part"] == "qr": return rows(qr.encode(q["text"], q["level"], q["better"]))
        if q["part"] == "fill":
            return strokes(qr.fill_modules(qr.encode(q["text"], q["level"], q["better"]), unbits(q["module"])))
        text, asked, level = q["text"], q["asked"], q["level"]
        old = qr.read_qr
        qr.read_qr = lambda data: qr.QrText(text, unbits(asked) if asked else None, level)
        try: s, side, least = qr.draw_qr_with_least(b"", unbits(q["width"]), unbits(q["height"]), unbits(q["side"]) if q["side"] else None)
        finally: qr.read_qr = old
        return {"strokes": strokes(s), "side": bits(side), "least": bits(least)}
    except DocumentError as e: return refusal(e)

def fill(kind, n):
    if kind == "digits": return "".join(R.choice("0123456789") for _ in range(n))
    if kind == "letters": return "".join(R.choice(qr._ALPHANUMERIC) for _ in range(n-1)) + "A" if n else ""
    if kind == "bytes": return "".join(R.choice("abcdefghijklmnop ./?=&") for _ in range(n-1)) + "a" if n else ""
    if kind == "cyrillic": return "".join(R.choice("абвгдеёжз") for _ in range(n//2)) + ("a" if n%2 else "")
    if kind == "emoji": return "".join(R.choice("🙂😀🚀") for _ in range(n//4)) + "a"*(n%4)
def most(kind, v, lv):
    mode = {"digits":1,"letters":2}.get(kind,4); room = 8*qr._capacity(v,lv) - 4 - qr._count_bits(mode,v)
    n = {1: room//10*3 + (2 if room%10>=7 else 1 if room%10>=4 else 0), 2: room//11*2 + (room%11>=6), 4: room//8}[mode]
    return min(n, (1<<qr._count_bits(mode,v))-1)
if __name__ == "__main__":
    qs=[]
    for v in range(1,41):
        for lv in "LMQH":
            for kind in ("digits","letters","bytes","cyrillic","emoji"):
                m = most(kind,v,lv)
                for n in (m, m+1):
                    qs.append({"part":"qr","text":fill(kind,n),"level":lv,"better":R.random()<.4})
                assert qs[-2]["text"]
    boundary=len(qs)
    for _ in range(1500):
        kind=R.choice(("digits","letters","bytes","cyrillic","emoji")); qs.append({"part":"qr","text":fill(kind,R.randint(0,120)),"level":R.choice("LMQH"),"better":R.random()<.5})
    al="0123456789ABCxyz $%*+-./:яЖ🙂\n\r\t\x00é٣²"
    for _ in range(1500):
        qs.append({"part":"qr","text":"".join(R.choice(al) for _ in range(R.randint(0,60))),"level":R.choice("LMQH"),"better":R.random()<.5})
    for t in ("7"*7089,"7"*7090,"A"*4296,"A"*4297,"7"*7089+"A","я"*100000,"","\x00","A"*7090,"7"*7090+"a","🙂"*2000): 
        for lv in "LMQH": qs.append({"part":"qr","text":t,"level":lv,"better":R.random()<.5})
    with Pool() as pool: ws=pool.map(py,qs,chunksize=8)
    compare("qr", qs, ws, key=lambda q:(q["text"][:40],len(q["text"]),q["level"],q["better"]))
    print("boundary", boundary, "refused", sum(isinstance(w,dict) for w in ws), "versions", len({len(w) for w in ws if isinstance(w,list)}))
    qs=[]
    for _ in range(1500):
        kind=R.choice(("digits","letters","bytes","cyrillic","emoji"))
        m=R.choice([R.uniform(.2,1),R.uniform(.7,5),.45,.9,1.35,.5625,.45000000001,R.randint(1,60)*.05,R.uniform(5,60),1e-3])
        qs.append({"part":"fill","text":fill(kind,R.randint(1,R.choice([30,30,100,400]))),"level":R.choice("LMQH"),"better":False,"module":bits(m)})
    for _ in range(4000):
        kind=R.choice(("digits","letters","bytes","cyrillic","emoji"))
        f=lambda: R.choice([R.uniform(5,200),R.randint(15,200),R.uniform(15,50),20.3,21.0,35.0])
        qs.append({"part":"draw_qr","text":fill(kind,R.randint(0,R.choice([20,60,300,1500]))),"level":R.choice([None,None,*"LMQH"]),"asked":bits(f()) if R.random()<.5 else R.choice([None,None,bits(0.0)]),"side":bits(f()) if R.random()<.3 else R.choice([None,None,None,bits(0.0),bits(-5)]),"width":bits(R.choice([140.0,f()])),"height":bits(R.choice([180.0,f()]))})
    with Pool() as pool: ws=pool.map(py,qs,chunksize=8)
    compare("qr-strokes", qs, ws, key=lambda q:(q["text"][:40],len(q["text"]),q["level"],{k:unbits(v) for k,v in q.items() if k in("module","asked","side","width","height") and v}))
    print("refused", sum(isinstance(w,dict) and "refused" in w for w in ws))

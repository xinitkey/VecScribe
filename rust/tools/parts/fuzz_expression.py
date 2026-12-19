import random, math, sys
from multiprocessing import Pool
from common import *
import numpy as np
from vecscribe.document import expression as E
R = random.Random(int(sys.argv[1]) if len(sys.argv)>1 else 15)
NAMES=[*E._ONE,*E._TWO,*E._CONSTANTS,"log2","log_3","log10","log_10","log123","log0","log1"]
real=dict(E._ONE)
def tanh(v):
    a=np.asarray(v,float); r=np.array([math.tanh(x) for x in a.ravel()]).reshape(a.shape); return r if a.shape else np.float64(r)
PATCH={"tanh":tanh,"th":tanh,"coth":lambda v:1.0/tanh(v),"cth":lambda v:1.0/tanh(v)}

def number():
    return R.choice([str(R.randint(0,9)),str(R.randint(0,999)),f"{R.randint(0,9)},{R.randint(0,99)}",f"{R.randint(0,9)}.{R.randint(0,999)}",f".{R.randint(0,99)}","2","0","1","0.5","2","3"])
def atom(d):
    k=R.random()
    if k<.35: return R.choice(["x","x","x","х"])
    if k<.6 or d<=0: return number()
    if k<.67: return R.choice(["pi","e","π","пи","е"])
    if k<.8: return "("+expr(d-1)+")"
    if k<.84: return "|"+expr(d-1)+"|"
    if k<.87: return "√"+R.choice(["","("])*0+atom(d-1)
    n=R.choice(NAMES)
    if n in E._TWO and (n in("min","max") or R.random()<.5): return f"{n}({expr(d-1)}{R.choice([';','; ',', '])}{expr(d-1)})"
    ex=R.choice(["","","","","²","^2","^-1","^(x)","⁻¹"])
    return n+ex+R.choice([f"({expr(d-1)})",f" {atom(d-1)}"," "+number()+"x"," -x"])
def power(d):
    a=atom(d)
    k=R.random()
    if k<.1: a+=R.choice(["²","³","⁻¹","⁻²","⁰","¹²"])
    elif k<.25: a+=R.choice(["^","**"])+R.choice(["","-","+"])+atom(d-1)
    return a
def term(d):
    out=power(d)
    for _ in range(R.choice([0,0,0,1,1,2])):
        out+=R.choice(["*","/","·","×",":","","", " ", "÷"])+power(d)
    return out
def expr(d):
    out=R.choice(["","","","-","+","−"])+term(d)
    for _ in range(R.choice([0,0,1,1,2])): out+=R.choice(["+","-"," + "," − "])+term(d)
    return out
JUNK=list("0123456789.,xyеху+-*/^()|;√⁻²³ sincotgeplrmaxπ[]{}<>=!&_\t\n ἟\x1fяЖ№²½é́🙂İſΣ")+NAMES+["**","log","log_","1e5"]
def junk():
    return "".join(R.choice(JUNK) for _ in range(R.randint(0,12)))
def broken():
    t=expr(R.randint(0,3)); 
    for _ in range(R.randint(1,3)):
        i=R.randint(0,len(t)); k=R.random()
        if k<.4: t=t[:i]+t[i+1:]
        elif k<.8: t=t[:i]+R.choice(JUNK)+t[i:]
        else: t=t[:i]
    return t
special=[0.0,-0.0,1.0,-1.0,2.0,-2.0,0.5,-0.5,3.0,math.inf,-math.inf,math.nan,math.pi,1e-300,-1e300,1e17,5e-324,math.e,-8.0,1.5]
def points():
    return special+[R.uniform(-10,10) for _ in range(16)]+[R.uniform(-1,1) for _ in range(6)]+[round(R.uniform(-9,9)) +0.0 for _ in range(4)]+[10**R.uniform(-12,12)*R.choice([-1,1]) for _ in range(4)]
def canon(v): return "nan" if math.isnan(v) else bits(v)
def py(q):
    try:
        if q["part"]=="written": return [[a,b] for a,b in E.written(q["text"],q["variable"] or "",q["comma"])],None
        out=[]
        for patched in (False,True):
            E._ONE.update({k:(PATCH[k] if patched else real[k]) for k in PATCH})
            if q["part"]=="constant": out.append(canon(E.constant(q["text"]))); continue
            e=E.Expression(q["text"],q["variable"] or "")
            at=np.array([unbits(v) for v in q["at"]])
            out.append({"varies":e.varies,"values":[canon(float(v)) for v in e(at)]})
        return out[1],out[0]
    except E.FormulaError as e: return {"refused":e.reason,"what":e.what,"message":str(e)},None
def fix(g):
    if isinstance(g,dict) and "values" in g: g["values"]=["nan" if math.isnan(unbits(v)) else v for v in g["values"]]
    elif isinstance(g,str) and math.isnan(unbits(g)): g="nan"
    return g
def ulps(a,b):
    if a=="nan" or b=="nan": return math.inf
    a,b=unbits(a),unbits(b)
    if a==b: return 0
    if math.isinf(a) or math.isinf(b): return math.inf
    return abs(a-b)/math.ulp(max(abs(a),abs(b)))
if __name__=="__main__":
    qs=[]
    for _ in range(20000): qs.append({"part":"expression","text":expr(R.randint(0,4)),"variable":"x","at":[bits(v) for v in points()]})
    for _ in range(20000): qs.append({"part":"expression","text":broken(),"variable":R.choice(["x","x","x","t",None]),"at":[bits(v) for v in special]})
    for _ in range(20000): qs.append({"part":"expression","text":junk(),"variable":R.choice(["x","x","t",None]),"at":[bits(v) for v in special[:6]]})
    for n in NAMES:
        for t in (f"{n}(x)",f"{n} x",f"{n}x",f"{n}²x",f"{n}^2 x",f"{n}^-1(x)",f"{n}",f"{n}()",f"{n}(x;2)",f"{n}(2;x)",f"{n}(x;x)",f"{n}(0;x)",f"{n}(x;0)",f"{n}(3;x)",f"{n}(-3;x)",f"{n}(x;-3)",f"{n}(0,5;x)",f"{n}e",f"{n} e",f"{n}π",f"{n} 2(x)",f"{n}^",f"{n}^-",f"{n}^x",f"{n}|x|",f"{n}√x",f"{n} {n} x"):
            qs.append({"part":"expression","text":t,"variable":"x","at":[bits(v) for v in points()+[R.uniform(-5,5) for _ in range(300)]]})
    for t in ["x^2","x**2","x^(2)","x²","x^x","x^1","x^3","x^-2","x^0.5","(x)^(1/3)","2^x","x^2.0","x^(1+1)","root(0.5;x)","root(x;0.5)"]:
        qs.append({"part":"expression","text":t,"variable":"x","at":[bits(v) for v in special+[R.uniform(-1e3,1e3) for _ in range(3000)]]})
    deep=[]
    for n in (38,39,40,41,60,200):
        for o,c in (("(",")"),("|",""),("√",""),("sin ",""),("sin(",")"),("2^",""),("-",""),("x^(",")"),("((",")"),("[","]"),("abs(",")"),("max(1;",")"),("sin^(",")")): deep.append(o*n+"x"+c*n)
    for t in deep+["x"*399,"x"*400,"x"*401," "*1000+"x"+" "*1000,"π"*200,"π"*201,"пи"*200,"9"*400,"0."+"1"*398,"x"+"²"*399,"x"+"⁻¹"*199,"-"*399+"x","+-"*199+"x","x+"*199+"x","x*"*199+"x","1/"*199+"x","log_"*99,"("*400,")"*400,"|"*400,"x"*1000000]:
        qs.append({"part":"expression","text":t,"variable":"x","at":[bits(v) for v in special]})
    n1=len(qs)
    for _ in range(3000): qs.append({"part":"constant","text":R.choice([expr(2).replace("x","2").replace("х","3"),junk(),broken()])})
    n2=len(qs)
    for _ in range(40000): qs.append({"part":"written","text":R.choice([expr(R.randint(0,4)),broken(),junk(),expr(1)]),"variable":R.choice(["x","x","t",None]),"comma":R.random()<.5})
    for t in deep: qs.append({"part":"written","text":t,"variable":"x","comma":True})
    with Pool() as pool: both=pool.map(py,qs,chunksize=100)
    gots=[fix(g) for g in run("expression",qs)]
    bad=[(q,w[0],g) for q,w,g in zip(qs,both,gots) if w[0]!=g]
    print(f"expressions {n1}, constants {n2-n1}, written {len(qs)-n2}: {len(bad)} differ (tanh of libm in Python); refused {sum(isinstance(g,dict) and 'refused' in g for g in gots)}")
    for q,w,g in bad[:12]:
        print("  Q",ascii(q["text"])[:200],q["part"],q.get("variable"))
        if isinstance(w,dict) and "values" in w and isinstance(g,dict) and "values" in g: print([(unbits(a),b if b=="nan" else unbits(b),c if c=="nan" else unbits(c)) for a,b,c in zip(q["at"],w["values"],g["values"]) if b!=c][:4])
        else: print("   ",str(w)[:200],"|",str(g)[:200])
    values=sum(len(g["values"]) for g in gots if isinstance(g,dict) and "values" in g)
    off=[(ulps(a,b),q["text"]) for q,w,g in zip(qs,both,gots) if isinstance(w[1],dict) for a,b in zip(w[1]["values"],g["values"]) if a!=b]
    print("values",values,"that differ from numpy with its own tanh",len(off), "all with tanh/coth", all(any(k in t for k in ("tanh","th","coth","cth")) for _,t in off))
    plain=[u for u,t in off if t in ("tanh(x)","th(x)","tanh x","th x")]; print("tanh alone: differ",len(plain),"max ulp",max(plain or [0])); plain=[u for u,t in off if t in ("coth(x)","cth(x)","coth x","cth x")]; print("coth alone: differ",len(plain),"max ulp",max(plain or [0]))
    texts=[R.choice([expr(1),junk(),broken()]) for _ in range(30000)]+[p+w+s for p in ("","x"," ","2","_","я","́","½",".","²","é","\n") for w in ("tg","ctg","arctg","arcctg","lg","TG","Lg","tG","arc","tgx","lgx","arctgx","xlg") for s in ("","x"," ","2","_","́","(","²","é")]+[c for c in map(chr,range(0x110000)) if not 0xd800<=ord(c)<0xe000]
    chunks=[texts[i:i+1000] for i in range(0,len(texts),1000)]
    compare("russian",[{"part":"russian","texts":c} for c in chunks],[[bool(E.RUSSIAN.search(t)) for t in c] for c in chunks],key=lambda q:"")
    print(len(texts),"texts")

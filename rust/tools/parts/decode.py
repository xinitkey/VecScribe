import json, random, subprocess
from PIL import Image, ImageDraw
from common import *
from fuzz_qr import fill, most
R = random.Random(14)
qs=[]
texts=["https://example.org","Привет, мир!","Съешь ещё этих мягких французских булок, да выпей чаю","01234567","HELLO WORLD","emoji 🙂 и текст","line one\nline two","こんにちは世界"]
for i,t in enumerate(texts): qs.append({"part":"qr","text":t,"level":"LMQH"[i%4],"better":i%2==0})
for v in range(1,41):
    kind=("digits","letters","bytes","cyrillic","emoji")[v%5]; lv="LMQH"[v%4]
    qs.append({"part":"qr","text":fill(kind,most(kind,v,lv)),"level":lv,"better":False})
for lv in "LMQH": qs.append({"part":"qr","text":fill("bytes",1273),"level":lv,"better":False})
for i in range(24): qs.append({"part":"qr","text":fill("cyrillic",R.randint(4,200)),"level":"LMQH"[i%4],"better":True})
rows=run("decode",qs)
paths=[]
for i,r in enumerate(rows):
    n=len(r); k=8; im=Image.new("L",((n+8)*k,)*2,255); d=ImageDraw.Draw(im)
    for y,row in enumerate(r):
        for x,c in enumerate(row):
            if c=="#": d.rectangle([(x+4)*k,(y+4)*k,(x+5)*k-1,(y+5)*k-1],fill=0)
    p=HERE/"qr"/f"m{i}.png"; im.save(p); paths.append(str(p))
def decode(paths):
    return json.loads(subprocess.run(["/usr/bin/osascript","-l","JavaScript",str(HERE/"barcodes.js"),*paths],capture_output=True,text=True,timeout=300,check=True).stdout)
got=decode(paths)
bad=[(q,g) for q,g in zip(qs,got) if not any(p==q["text"] for _,p in g)]
print("modules:",len(qs),"codes,",len(qs)-len(bad),"read back exactly; sizes",sorted({len(r) for r in rows})[0],"..",sorted({len(r) for r in rows})[-1])
for q,g in bad: print("  ",len(q["text"]),q["level"],[ (s,p[:30] if p else p,len(p or "")) for s,p in g])
# drawn with a pen of 0.45 mm
qs=[]
for i in range(48):
    kind=("bytes","cyrillic","digits","letters")[i%4]
    qs.append({"part":"draw_qr","text":texts[i] if i<len(texts) else fill(kind,R.randint(5,160)),"asked":bits(R.uniform(28,60)) if i%3 else None,"side":None,"level":[None,"L","M","Q","H"][i%5],"width":bits(140),"height":bits(180)})
out=run("decode-strokes",qs); paths=[]; kept=[]
for i,(q,o) in enumerate(zip(qs,out)):
    if "refused" in o: continue
    k=20; side=unbits(o["side"]); im=Image.new("L",(int(side*k)+1,)*2,255); d=ImageDraw.Draw(im); w=round(.45*k)
    for s in o["strokes"]:
        v=[unbits(x)*k for x in s]; pts=list(zip(v[::2],v[1::2]))
        d.line(pts,fill=0,width=w,joint="curve")
        for x,y in pts: d.ellipse([x-w/2,y-w/2,x+w/2,y+w/2],fill=0)
    p=HERE/"qr"/f"s{i}.png"; im.save(p); paths.append(str(p)); kept.append(q)
got=decode(paths)
bad=[(q,g) for q,g in zip(kept,got) if not any(p==q["text"] for _,p in g)]
print("strokes:",len(kept),"codes drawn (",len(qs)-len(kept),"refused as too small ),",len(kept)-len(bad),"read back exactly")
for q,g in bad: print("  ",len(q["text"]),q["level"],g and [(s,(p or "")[:30]) for s,p in g])

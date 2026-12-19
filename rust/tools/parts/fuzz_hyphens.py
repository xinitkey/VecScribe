import random, unicodedata
from common import *
from vecscribe.layout.hyphenation import break_points
R = random.Random(12)
cyr="абвгдеёжзийклмнопрстуфхцчшщъыьэюяіїє"; lat="abcdefghijklmnopqrstuvwxyz"; odd="İıſᲀᲁᲂᲃᲄᲅᲆḰ-'’ 1²ǅªßΣςąçñøÄ🙂­\n_"
assigned=[chr(i) for i in range(0x110000) if not 0xd800<=i<0xe000 and unicodedata.category(chr(i))!="Cn"]
words=[]
def w(al,n): return "".join(R.choice(al) for _ in range(n))
for _ in range(30000): words.append(w(cyr, R.randint(0,20)))
for _ in range(10000): words.append(w(lat, R.randint(0,16)))
for _ in range(10000): words.append(w(cyr+lat+odd, R.randint(0,20)))
for _ in range(10000):
    t=w(cyr+lat, R.randint(0,12)); words.append(R.choice([t.upper(), t.title(), t.capitalize(), t.swapcase(), "".join(c.upper() if R.random()<.5 else c for c in t)]))
for _ in range(5000): words.append(w(assigned, R.randint(1,6))+w(cyr, 6)+w(odd, 2).upper())
# every code point Python 3.10 knows, between letters, alone, and beside a capital
for c in assigned: words += ["ма"+c+"ама", "М"+c, c+"аба"]
for t in ("параллелограмм "*50, "ма"*3000, "ь"*500, "бв"*500, "аеиоу"*200): words.append(t)
chunks=[words[i:i+500] for i in range(0,len(words),500)]
bad=compare("hyphens",[{"part":"hyphens","words":c} for c in chunks],[[break_points(x) for x in c] for c in chunks],show=0)
print(len(words),"words")
n=0
for q,ws,g in bad:
    for a,b,c in zip(q["words"],ws,g):
        if b!=c:
            n+=1
            if n<40: print(ascii(a),[unicodedata.category(x) for x in a][:3],b,c)
print(n,"words differ")

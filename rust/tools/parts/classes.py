import re, sys, unicodedata
from vecscribe.layout import hyphenation as h
allc=[chr(i) for i in range(0x110000) if not 0xd800<=i<0xe000]
for n,s in (("V",h._V),("C",h._C),("X",h._X),("ANY",h._ANY)):
    r=re.compile(f"[{s}]",re.I)
    got="".join(c for c in allc if r.match(c))
    base=set(s)|set(s.upper())
    print(n, len(got), [f"{c} U+{ord(c):04X}" for c in got if c not in base], [c for c in base if c not in got])
for pat in (r"[ymdhsгдчс]", r"[а-яё]", r"[a-z]", "g","e","n","r","a","l","c","t","h","m","y","d","s","p","/"):
    r=re.compile(pat,re.I); print(pat, [f"{c} U+{ord(c):04X}" for c in allc if r.match(c) and c not in pat and c not in pat.upper()][:70])
print("title", [f"{ord(c):04X}" for c in allc if unicodedata.category(c)=="Lt"])
print("space", [f"{ord(c):04X}" for c in allc if c.isspace()])
print("N not numeric", [f"{ord(c):04X}" for c in allc if unicodedata.category(c)[0]=="N" and not c.isnumeric()])
print("numeric not N/L", [f"{ord(c):04X}" for c in allc if unicodedata.category(c)[0] not in "NL" and c.isnumeric()])
print("decimal != Nd", [f"{ord(c):04X}" for c in allc if (unicodedata.category(c)=="Nd")!=c.isdecimal()])
z=[ord(c) for c in allc if c.isdecimal() and unicodedata.decimal(c)==0]
print(len(z), all(all(chr(a+i).isdecimal() and unicodedata.decimal(chr(a+i))==i for i in range(10)) for a in z), sum(c.isdecimal() for c in allc))

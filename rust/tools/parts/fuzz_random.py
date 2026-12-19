import random, sys, numpy as np
from common import *
R = random.Random(11)
qs, ws, total = [], [], 0
seeds = [0,1,2,3,77,123456789,2**31,2**32-1,2**32,2**32+1,2**53,2**63-1,2**63,2**64-1] + [R.getrandbits(R.choice([8,16,31,32,33,48,63,64])) for _ in range(700)]
big = [0, 2**64, 2**64+1, 2**96, 10**40, 2**20000+5, (1<<(32*624)), (1<<(32*700))+7] + [R.getrandbits(R.choice([65,100,128,1000,19968,20000,30000])) for _ in range(100)]
for s in seeds:
    n = R.choice([1, 8, 623, 624, 700, 1500]); a, b = R.choice([(-0.25,.5),(0.0,1.0),(R.uniform(-1e3,1e3),R.uniform(-1e3,1e3)),(-1.0,1.0),(5.0,-5.0),(0.0,0.0)])
    r = random.Random(s)
    qs.append({"part":"random","seed":[],"short":s,"a":bits(a),"b":bits(b),"count":n})
    ws.append([bits(r.uniform(a,b) if i%3==0 else r.random()) for i in range(n)]); total += n
for s in big:
    n = 700; r = random.Random(s); w = []
    x = s
    while x: w.append(x & 0xffffffff); x >>= 32
    qs.append({"part":"random","seed":w,"a":bits(-1),"b":bits(1),"count":n})
    ws.append([bits(r.uniform(-1.0,1.0) if i%3==0 else r.random()) for i in range(n)]); total += n
r = random.Random(424242); n = 300000
qs.append({"part":"random","seed":[],"short":424242,"a":bits(-1),"b":bits(1),"count":n}); ws.append([bits(r.uniform(-1.0,1.0) if i%3==0 else r.random()) for i in range(n)]); total += n
bad = compare("python-random", qs, ws, key=lambda q:(q.get("short"),q["count"],len(q["seed"])))
print("numbers", total)
qs, ws, total = [], [], 0
for s in seeds:
    n = R.choice([1, 8, 100, 1000]); a, b = R.choice([(-0.2,.2),(0.0,1.0),(-0.12,.12),(-.3,.3),(R.uniform(-1e3,1e3),R.uniform(1e3,2e3)),(0.0,0.0)])
    g = np.random.default_rng(s)
    v = [*g.random(n), *g.uniform(a, b, n), *g.random(n)]
    qs.append({"part":"numpy_random","seed":s,"a":bits(a),"b":bits(b),"count":n}); ws.append([bits(x) for x in v]); total += len(v)
g = np.random.default_rng(1); n=200000; v=[*g.random(n), *g.uniform(-.2,.2,n), *g.random(n)]
qs.append({"part":"numpy_random","seed":1,"a":bits(-.2),"b":bits(.2),"count":n}); ws.append([bits(x) for x in v]); total += len(v)
bad = compare("numpy-random", qs, ws, key=lambda q:(q["seed"],q["count"]))
print("numbers", total)

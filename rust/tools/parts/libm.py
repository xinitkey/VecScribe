import math, numpy as np
rng=np.random.default_rng(5)
xs=np.concatenate([rng.uniform(-10,10,200000), rng.uniform(-1,1,100000), 10**rng.uniform(-300,300,100000)*rng.choice([-1,1],100000), np.array([0.0,-0.0,np.inf,-np.inf,np.nan,1,-1,2,0.5])])
np.seterr(all="ignore")
def safe(f):
    def g(v):
        try: return f(v)
        except ValueError: return math.nan
        except OverflowError: return math.inf
    return g
import ctypes
libm=ctypes.CDLL("libSystem.dylib")
for name,c in (("sin","sin"),("cos","cos"),("tan","tan"),("arcsin","asin"),("arccos","acos"),("arctan","atan"),("sinh","sinh"),("cosh","cosh"),("tanh","tanh"),("exp","exp"),("log","log"),("log10","log10"),("cbrt","cbrt"),("sqrt","sqrt")):
    f=getattr(libm,c); f.restype=ctypes.c_double; f.argtypes=[ctypes.c_double]
    arr=getattr(np,name)(xs)
    one=np.array([getattr(np,name)(np.float64(v)) for v in xs])
    want=np.array([f(v) for v in xs])
    eq=lambda a,b: int((~((a==b)&(np.signbit(a)==np.signbit(b))|np.isnan(a)&np.isnan(b))).sum())
    def ulps(a,b):
        k=np.isfinite(a)&np.isfinite(b); 
        return np.max(np.abs(a[k]-b[k])/np.spacing(np.maximum(np.abs(a[k]),1e-300))) if k.any() else 0
    print(name,"array/scalar differ",eq(arr,one),"array/libm",eq(arr,want),"max ulp",ulps(arr,want), "sample", [ (xs[i],arr[i],want[i]) for i in np.flatnonzero(~((arr==want)|np.isnan(arr)&np.isnan(want)))[:2]])
# pow
a=np.abs(xs); pw=libm.pow; pw.restype=ctypes.c_double; pw.argtypes=[ctypes.c_double]*2
ys=rng.uniform(-5,5,len(xs))
r=np.power(a,ys); w=np.array([pw(p,q) for p,q in zip(a,ys)]); print("pow", eq(r,w), ulps(r,w))
for e in (2.0,3.0,0.5,-1.0,1.0,0.0,-2.0,1/3):
    r=np.power(xs,np.float64(e)); w=np.array([pw(p,e) for p in xs]); one=np.array([np.power(np.float64(p),np.float64(e)) for p in xs]); v=np.power(xs,np.full(len(xs),e))
    print("pow",e,"scalar exp/libm",eq(r,w),"one by one/libm",eq(one,w),"vector exp/libm",eq(v,w))
z=np.array([0.0,-0.0,1.0,np.nan]*9)
for f in (np.minimum,np.maximum):
    for s in (0.0,-0.0,np.nan,1.0):
        print(f.__name__, s, f(z,np.float64(s))[:4], f(np.float64(s),z)[:4], [f(np.float64(q),np.float64(s)) for q in z[:4]], f(z,np.full(36,s))[:4], f(z[:1],np.float64(s)), f(z[1:2],np.float64(s)))
print("sign", np.sign(np.array([-0.0,0.0,np.nan,-3])), np.floor(np.array([-0.0,-0.5])), np.remainder(np.array([-0.0,3.0,-3,np.inf,np.nan,-1e300,1e17, 2.5,-2.5]),2), np.float64(-3.0)%2, np.float64(-0.0)%2, np.float64(np.inf)%2)

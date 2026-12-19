"""Tables of the double-byte code pages, from Python's codecs: for each page its 256 single bytes, then the pairs of a
lead byte from 0x81 to 0xFE and a trail byte from 0x31 to 0xFE, little-endian u16; 0 for what is no character, 1 for
a lead byte."""
import struct,sys
out=bytearray()
for name in ('cp932','gbk','cp949','cp950','johab'):
    singles=[]; bad=0
    for b in range(256):
        try:
            c=bytes([b]).decode(name); assert len(c)==1; v=ord(c); 
            assert v not in(1,) or b==1
        except UnicodeDecodeError as e: v=0xFFFF if 'incomplete' in e.reason else 0xFFFE
        singles.append(v)
    out+=struct.pack('<256H',*singles)
    n=0; other=0
    for lead in range(256):
        for trail in range(256):
            if singles[lead]!=0xFFFF: continue
            try: c=bytes([lead,trail]).decode(name)
            except UnicodeDecodeError as e:
                assert (e.start,e.end)==(0,1),(name,lead,trail,e)
                c=None
            if not(0x81<=lead<=0xFE and 0x31<=trail<=0xFE): assert c is None,(name,hex(lead),hex(trail),c)
            if c is not None: assert len(c)==1 and 0<ord(c)<0xFFFE; n+=1
            if 0x81<=lead<=0xFE and 0x31<=trail<=0xFE: pass
    for lead in range(0x81,0xFF):
        for trail in range(0x31,0xFF):
            v=0
            if singles[lead]==0xFFFF:
                try: v=ord(bytes([lead,trail]).decode(name))
                except UnicodeDecodeError: pass
            out+=struct.pack('<H',v)
    print(name,n,[hex(i) for i,v in enumerate(singles) if v==0xFFFE],[hex(i) for i,v in enumerate(singles) if i>0x7f and v<0xFFFE][:4])
open(sys.argv[1],'wb').write(out); print(len(out))
import zlib; print(len(zlib.compress(bytes(out),9)))

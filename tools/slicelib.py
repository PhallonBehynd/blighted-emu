"""Reads the element trees that slice-json wrote."""
import json, os, struct, zlib
R=os.path.dirname(os.path.abspath(__file__))+'/'
crc=lambda s:'%08x'%zlib.crc32(s.lower().encode())
class E:
    __slots__=('n','t','v','c')
    def __init__(s,j): s.n,s.t,s.v,s.c=j[0],j[1],bytes.fromhex(j[2]),[E(x) for x in j[3]]
    def walk(s):
        yield s
        for x in s.c: yield from x.walk()
    def kid(s,name):
        k=name if len(name)==8 and all(ch in '0123456789abcdef' for ch in name) else crc(name)
        return next((x for x in s.c if x.n==k),None)
    def find(s,name):
        k=name if len(name)==8 and all(ch in '0123456789abcdef' for ch in name) else crc(name)
        return next((x for x in s.walk() if x.n==k),None)
    u=property(lambda s:int.from_bytes(s.v,'big'))
    f=property(lambda s:struct.unpack('>f',s.v)[0])
    s=property(lambda s:s.v.decode('latin1'))
def load(path=R+'pack/slices1.jsonl'):
    out={}
    for l in open(path):
        j=json.loads(l); out[j['path']]=(j['asset'],j['sub_id'],E(j['tree']))
    return out
def components(root):
    """(entity id, entity name, component element, replica index or 0) of every component"""
    COMP=crc('Components'); IDX=crc('m_replicationIndex')
    for e in root.walk():
        k=e.kid('Components')
        if k is None: continue
        i=next((x.v.hex() for x in e.walk() if x.t=='d6597933'),None); n=e.kid('Name')
        for c in k.c:
            # a slice's root entity holds its other entities: take a component's own index alone
            x=next((y for y in c.walk() if y.n==IDX),None)
            yield i,(n.s if n else ''),c,(x.u if x else 0)
def comp_id(c): return next((x.v.hex() for x in c.walk() if x.t=='d6597933'),None)

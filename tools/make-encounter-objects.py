#!/usr/bin/env python3
"""Builds open-world/encounter-objects.json: the objects that a world event or an instance puts down
for the players to use (chests, levers, glyphs, portals), from the game's own slices.
A slice is listed when a player can gather it, or when the server's scripts name it. Its first states
follow the rules that the genuine rows of the source's tests show: a delayed event that starts by itself
(59e380bd) shows its delay, any other 0. Genuine rows (GENUINE) are taken as they are.
Args: <dungeon-scripts.json> <mob-prefabs.json> <out.json>"""
import glob, json, re, struct, sys, zlib
import slicelib as sl
from sliceshow import load_some, flat
R=sl.R; W=R+'../source/bins/sim/src/world/'
CLS={'6c2fc842':'pos','04a':'x'}
# The holdout's solid door and door animation: no player uses them, the genuine test (world_event_doors.rs) shows both stand.
HOLDOUT={'slices/pois/ancient/design/holdout/worldevent_object_holdout_door_%s.dynamicslice'%k for k in('solid','anim')}; DOOR='0ff532c2'
POS,GAT,EVT,TIM,OBS,VIT,DMG='6c2fc842','0b382af4','d353f7e8','711f015c','fecc8785','0c848755','1bd9d601'
src=open(W+'encounter_roots.rs').read()
one=lambda n:re.search(r'const %s: [^=]*= ([^;]+);'%n,src).group(1)
strings=lambda t:re.findall(r'"([^"]+)"',t)
slices=re.findall(r'slice: "([^"]+)"',src[src.index('const DEFENDED_OBJECTS'):src.index('const GATHER_VANISHES')])+[]
vanish=re.findall(r'slice: "([^"]+)"',src[src.index('const GATHER_VANISHES'):src.index('const GATHERED_INTERACT')])
i=src.index('const CURSED_CHESTS'); chests=[(vanish[int(a)],b,json.loads(c)) for a,b,c in re.findall(r'\(\s*(\d),\s*"([0-9a-f]{32})",\s*r#"(\[.*?\])"#',src[i:i+2500],re.S)]
GENUINE={slices[0]:(strings(one('SUPPLY_ASSET'))[0],strings(one('SUPPLY_MEMBERS'))),slices[1]:(strings(one('BARREL_ASSET'))[0],strings(one('BARREL_MEMBERS')))}
GENUINE.update({p:(a,m) for p,a,m in chests})
named=set()
for f in glob.glob(R+'../source/bins/sim/src/**/*.rs',recursive=True): named|={x.lower() for x in re.findall(r'"(slices/[A-Za-z0-9_/\-]+\.dynamicslice)"',open(f).read())}
sc=json.load(open(sys.argv[1])); targets=set()
def look(x):
    if isinstance(x,dict):
        if x.get('path','') and str(x['path']).endswith('.dynamicslice') and not x.get('mob'): targets.add(x['path'].lower())
        for v in x.values(): look(v)
    elif isinstance(x,list):
        for v in x: look(v)
look(sc['game_modes'])
mobs={r['asset'] for r in json.load(open(sys.argv[2]))}
half=lambda f:struct.pack('>e',f).hex()
def cls(n): return bytes([n]).hex() if n<64 else '%02x%02x'%(0x80|(n&63),n>>6)
# The variant a slice selects (its look, and what a use of it gathers) goes out as its row in the game's variant table;
# rows extracted from the client build's 32 variation datasheets. Retail always sends it; without it the client shows no variant.
VAR='4a2d9c0a'; ROWS=json.load(open(R+'pack/variation-rows.json'))
# The recording's (older client build's) row of the one-way door: the genuine test compares it, the server puts this build's row in at the start.
RECORDED_ROW={'slices/pois/ancient/design/holdout/worldevent_object_holdout_oneway_setup.dynamicslice':682}; unknown=[]
def variation(p,x,c):
    f=dict(flat(c)); t,v=[str(f.get(k,'')).strip("'").lower() for k in('/095a1d04','/m_selectedVariant')]
    n=RECORDED_ROW.get(p,ROWS.get(t,{}).get(v))
    if n is None: unknown.append((p,t,v)); return []
    return [mem(x,14,'0101%02x'%n if n<256 else '0102%04x'%n)]
mem=lambda i,k,b:'%02x%s%s'%(i,cls(k),b)
S=load_some(lambda p:p in targets or p in named); rows=[]; why={}
for p,(asset,sub,root) in sorted(S.items()):
    C=[(n,c,x) for i,n,c,x in sl.components(root) if x and c.t!='afd304e4']; T=[c.t for n,c,x in C]
    if p in GENUINE: rows.append(dict(asset=GENUINE[p][0],slice=p,members=GENUINE[p][1])); why['genuine']=why.get('genuine',0)+1; assert GENUINE[p][0]==asset,(p,asset); continue
    if p==slices[2]:
        # The second barrel: the source describes its retail capture (30 health, level 6, vitals on 1, 8, 9, 10).
        # Its bodies are the first barrel's with its own health, level and vitals id.
        first=GENUINE[slices[1]][1]; vit=next(c for n,c,x in C if c.t==VIT).find('9304da38').s; crc='%08x'%zlib.crc32(vit.lower().encode())
        life=first[0][4:].replace('42400000','41f00000').replace('5fdbccf3',crc).replace('0000000a0030','00000006001e'); m=[]
        assert first[0][4:].count('5fdbccf3')==2 and life.endswith('00000006001e')
        for n,c,x in C:
            if c.t==VIT: m.append(mem(x,15,life))
            elif c.t==DMG: m.append(mem(x,1528,'01030000000020'))
            elif c.t==POS: m.append(first[2])
            elif c.t==EVT: m.append(mem(x,3139,'0103000000'))
        assert first[2].startswith('03') and [x for n,c,x in C if c.t==POS]==[3]
        m.sort(key=lambda x:int(x[:2],16)); rows.append(dict(asset=asset,slice=p,members=m)); why['after its described capture']=1; print('second barrel',vit,[x[:6] for x in m]); continue
    if asset in mobs or T.count(POS)!=1: continue
    if GAT not in T and p not in HOLDOUT and not (p in named and p in targets or 'chaplain_portal' in p): continue
    if VIT in T and GAT not in T: continue
    m=[]
    for n,c,x in C:
        if c.t==POS: m.append(mem(x,13,'0101'+'00'*10))
        elif c.t==GAT: m.append(mem(x,12,'010104'))
        elif c.t==EVT:
            a=c.find('59e380bd'); d=c.find('m_timeDelaySeconds'); m.append(mem(x,3139,'0103'+(half(d.f) if a is not None and a.v==b'\x01' and d is not None else '0000')+'00'))
        elif c.t==TIM: m.append(mem(x,1647,'010300010201000001020100000000'))
        elif c.t==OBS: m.append(mem(x,2187,'010100'))
        elif c.t==VAR: m+=variation(p,x,c)
        elif c.t==DOOR: m.append(mem(x,2330,'010101'))
    m.sort(key=lambda x:int(x[:2],16)); rows.append(dict(asset=asset,slice=p,members=m)); k='can be used by a player' if GAT in T else 'named by a script'; why[k]=why.get(k,0)+1
json.dump(dict(props=rows),open(sys.argv[3],'w'),indent=1)
print('variants not in the tables:',unknown)
print(len(rows),'objects',why,'| targets without an enemy',len(targets),'of which read',len(targets&set(S)))
r=next(r for r in rows if r['slice'].endswith('chaplain_portal.dynamicslice'))
want="02af19010300010201000001020100000000 03af19010300010201000001020100000000 0483310103000000 0583310103000000 0683310103000000 0783310103460000 0883310103460000".split()
print('portal equals retail:',r['asset']=='89591a0b32745091b73aaec9bcd06fa3' and [x for x in r['members'] if x[2:4]!='0d']==want)

#!/usr/bin/env python3
"""make-nests.py <slices.jsonl> <out.json>: what each nest totem spawns by itself (its AI_Spawner):
enemy row, how many it keeps alive, respawn seconds, the first wait, and its spawn places."""
import sys, os, json, struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from slicelib import *
dbl=lambda e:struct.unpack('>d',e.v)[0] if e is not None and len(e.v)==8 else (e.f if e is not None and len(e.v)==4 else 0.0)
prefabs={}
P=os.path.expanduser('~/AeternumServer/source/local-data/content/25810808/mobs/mob-prefabs.json')
for m in json.load(open(P)):
    if 'nest' in m['vitals_name'].lower(): prefabs.setdefault(m['asset'],[]).append((m['vitals_id'],m['vitals_name']))
out=[]
for path,(asset,sub,root) in load(sys.argv[1]).items():
    sp=None; places={}
    for i,n,c,x in components(root):
        if c.find('m_liveCount') is not None: sp=(i,n,c)
        for e in c.walk():
            if e.n in(crc('Transform'),crc('World Transform'),crc('Local Transform'),crc('Parent Transform')) and len(e.v)>=40:
                places.setdefault(i,{})[e.n]=(e.t,e.v.hex())
    if not sp: print('no spawner',path); continue
    i,n,c=sp
    var=next((d for j,m,d,_ in components(root) if j==i and d.find('m_vitalsTableRowId') is not None),None)
    ids=[x.v.hex() for x in c.find('m_locations').walk() if x.t=='d6597933']
    print(path); print('  row',var and var.find('m_vitalsTableRowId').s,'cat',var and var.find('m_vitalsCategoryTableRowId').s,'level',var and var.find('m_vitalsLevel').u,'live',c.find('m_liveCount').u,'respawn',dbl(c.find('m_minRespawnRange')),dbl(c.find('m_maxRespawnRange')),'keep',c.find('m_maintainPopulation').u,'enable',c.find('m_spawnOnEnable').u)
    print('  alias',c.find('m_aliasAsset').v[24:].decode('latin1')[-80:], 'slice', c.find('m_sliceAsset').v[24:].decode('latin1')[-80:]); print('  names',prefabs.get(asset)); print('  places',ids,[places.get(k) for k in ids])

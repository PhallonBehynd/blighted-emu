"""Builds an approximate mobs/mob-prefabs.json from the game's own creature slices
(recovered/creatures.json). Component numbers come from the slices. State bodies come from the one
genuine record in the public source (the gold pistoleer); the vitals state is left to the server."""
import json, os, zlib, sys
import os; R=os.environ.get('SERVER_ROOT','.')+'/'
D=os.environ.get('CREATURES',R+'recovered/')  # folder of creatures.json and creature-weapons.json
ALC='30ed0ace51dd48b9ba412fa6775cd106'; VIT='0c8487551f414408b2be0a3627674f50'
DMG='1bd9d6019de84a8bb115bb534eb6020c'; GAT='0b382af4794646989223206d1187b612'
EVT='d353f7e84266f74919a1aa2c3841fbca'; POS='6c2fc842f4514b459d7da6ee954df025'
# a place state (class 13) with a place alone; the server writes the real place over it
PLACE='0101'+'00'*10
t=json.load(open(R+'source/bins/sim/src/world/testdata/gold-pistoleer-prefab.json'))[0]
body={m['class']:m['body'] for m in t['first_members']}
DOLL='ba93b9ff7a7e4028889e12d418a11c71'
weapons=json.load(open(D+'creature-weapons.json'))
def packed(v):  # the 'wide prefixed' number form
    if v<0x80: return bytes([v])
    if v<0x4000: return bytes([0x80|(v&0x3f),v>>6])
    assert v<0x200000; return bytes([0xc0|(v&0x1f),(v>>5)&0xff,v>>13])
def paperdoll(asset):  # the main and off hand items, drawn, as in the genuine record
    held={}
    for x in weapons.get(asset,[]):
        if x['slot'] in (24,27) and x['index']: held.setdefault(x['slot'],x['index'])
    if not held: return None
    bits=sum(1<<slot for slot in held).to_bytes(7,'little'); n=bytes([len(held)]); held=sorted(held.items())
    return (b'\x04\x1f'+bytes(7)+bits+bits+b'\0\1\x09'+n+b''.join(slot.to_bytes(4,'big') for slot,_ in held)
      +b'\0\1\x09'+n+b''.join(packed(i)+bytes(9) for _,i in held)).hex()
assert paperdoll(t['asset'])==body[3183], paperdoll(t['asset'])
# Enemies whose spawner names a creature slice through a summon circle only (Legacy of Crassus): the
# slices its encounter's own targets list (dungeon-scripts.json, WorldBoss_SpawnGroup_*_Crassus).
LINKED={'e2b4343165e95b0aa3f544b31cea3b65':['CorruptedLegion_Cyclops_LOC_BOSS_00'],
 '19a956c91f4353ec9d5a7a3fc64f3f58':['CorruptedLegion_Cyclops_LOC_BOSS_01'],
 '71ed382b8e4358b184c81eadb020e27b':['Legion_Signifer_LOC_BOSS'],
 '8ffa817ed795568aa5a3dd6b7e436a73':['Legion_Legionnaire_LOC_BOSS'],
 '3b4ebf814de65ddc93a4162f71bb4065':['Legion_Legionnaire_NoShield_LOC_BOSS'],
 '8a9c1d7ec6b85f77a261c8230bc9e34c':['Legion_Sagittarii_LOC_BOSS']}
rows=[]; skipped=0; armed=0; standing=0
for asset,c in sorted(json.load(open(D+'creatures.json')).items()):
    c['spawned_vitals']=c['spawned_vitals']+LINKED.get(asset,[])
    at=lambda k:[i for ty,i in c['components'] if ty==k and i]
    if not at(ALC) and len(at(VIT))==1 and len(at(POS))==1:
        # It has health and a place but no movement state: it stands (the totem
        # Lost_Totem_60, the Ennead obelisk). One that takes hits (a damage receiver) is a mob, any
        # other an object that carries its boss's health row (the siren's tornado).
        hit=at(DMG)[:1]; m=[(i,1528) for i in hit]+[(i,12) for i in at(GAT)[:1]]+[(i,3139) for i in at(EVT)]
        m=[{'component':i,'class':k,'body':body[k]} for i,k in m]+[{'component':at(POS)[0],'class':13,'body':PLACE}]
        m.sort(key=lambda x:x['component'])
        for name in sorted(set(c['spawned_vitals'])|set(c['own_vitals'])):
            vid=zlib.crc32(name.lower().encode()); first=m
            if not hit:
                # An object is shown as its row says, and the server adds no health of its own: it gets the
                # health state of the retail barrel with its own vitals id. INFERRED: 1 health, level 1.
                life='01ff'+'3f800000'+'00000000000bc99526ff8fd52b0000000000000000ff00'+'3f800000'+'0000'+'3f8000004f0000'+'%08x'%vid*2+'00000001'+'0001'
                first=sorted(m+[{'component':at(VIT)[0],'class':15,'body':life}],key=lambda x:x['component'])
            rows.append(dict(vitals_id=vid,vitals_name=name,asset=asset,sub_id=2,
              position_component=at(POS)[0],vitals_component=at(VIT)[0],first_members=first,death_members=[],drawn_members=[],
              seen=1,behaviour=dict(hurt=len(hit),struck=0,moved=0),skipped_classes=[])); standing+=1
        continue
    if len(at(ALC))!=1 or len(at(VIT))!=1: skipped+=bool(c['spawned_vitals'] or c['own_vitals']); continue
    m=[(i,1528) for i in at(DMG)[:1]]+[(at(ALC)[0],11)]+[(i,12) for i in at(GAT)[:1]]+[(i,3139) for i in at(EVT)]
    m=[{'component':i,'class':k,'body':body[k]} for i,k in sorted(m)]
    doll=paperdoll(asset)
    if doll and at(DOLL): m=sorted(m+[{'component':at(DOLL)[0],'class':3183,'body':doll}],key=lambda x:x['component']); armed+=1
    for name in sorted(set(c['spawned_vitals'])|set(c['own_vitals'])):
        rows.append(dict(vitals_id=zlib.crc32(name.lower().encode()),vitals_name=name,asset=asset,sub_id=2,
          alc_component=at(ALC)[0],vitals_component=at(VIT)[0],first_members=m,death_members=[],drawn_members=[],
          seen=10 if name in c['spawned_vitals'] else 5,behaviour=dict(hurt=0,struck=0,moved=0),skipped_classes=[]))
# check against the genuine record
g=next(r for r in rows if r['asset']==t['asset'] and r['vitals_id']==t['vitals_id'])
assert g['alc_component']==t['alc_component'] and g['vitals_component']==t['vitals_component']
have={(m['component'],m['class']) for m in g['first_members']}; want={(m['component'],m['class']) for m in t['first_members']}
assert have<=want, have-want
print('left out of the genuine record:',sorted(want-have))
# Walls, buildings, siege weapons and the trees a world boss snaps also hold health, but are no enemies.
NOT_ENEMIES=('slices/structures/','slices/outpostrush/structures/')
GENERIC={'Structure','Player','SpellBot_00','WB_TreeSoftwoodMedium','WB_TreeSoftwoodSmall','WB_TreeSoftwoodLarge'}
creatures=json.load(open(D+'creatures.json')); path=lambda r:creatures[r['asset']]['path']
rows=[r for r in rows if not path(r).startswith(NOT_ENEMIES) and r['vitals_name'] not in GENERIC and not r['vitals_name'].startswith(('SiegeWeapon','OR_SiegeWeapon'))]
# An enemy that had a look keeps it: a creature that the first list (recovered/creatures.json)
# did not hold is never the default of an enemy that it did.
first=json.load(open(R+'recovered/creatures.json')); known={r['vitals_id'] for r in rows if r['asset'] in first}
for r in rows:
    if r['vitals_id'] in known and r['asset'] not in first: r['seen']=1
json.dump(rows,open(sys.argv[1],'w'))
print(len(rows),'rows',len({r['vitals_id'] for r in rows}),'enemy kinds; slices skipped',skipped,'; creatures with a weapon in hand',armed,'; that stand',standing)

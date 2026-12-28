#!/usr/bin/env python3
"""Builds wars/war-forts.json from the game files alone (no capture of the retail game).
Inputs in recovered/pack/: slices1.jsonl (slice-json.rs), fort-layouts.json (fort-layouts.rs),
ranged-attacks.json (ranged-attacks.rs), siege-tables.txt (siege-tables.rs); recovered/places.txt.
Checked against the genuine values that the tests of the source hold: see check() below.
INFERRED, not in the game files: which weapon starts on which socket (SOCKETS), the starting tier
(TIER), the entity ids (GdeRef), the order of the capture points 2 and 3, the kinds of the gates in
the siege data. Args: <out.json>"""
import hashlib, re, sys
from fortlib import *
import slicelib as sl
from slicelib import crc
from sliceshow import flat, load_some
TIER=2
TERRITORY={'brightwood':2,'everfall':4,'reekwater':5,'windsward':6,'queensport':8,'cutlasskeys':10,'mourningdale':11,'monarchsbluffs':12,'weaversfen':13,'edengrove':14,'restlessshores':15,'brimstonesands':16,'dunwood':17}
SG='slices/structures/siege/'
T=dict(POS='6c2fc842',VIT='0c848755',DMG='1bd9d601',OWN='2a333c23',BLD='359f8468',CON='91b8850b',OBS='fecc8785',SPAWN='8067684d',ACT='b69045a3',TER='e1d78b60',TUR='19e7311e',EVT='d353f7e8',EFF='5c822d39',GEN='476b4b9f',DOOR='0ff532c2',CAP='28cca696',PRJ='5637158a',WPN='b51d2e0a',COST='fa8cf733',TRIG='1a4bac98',VOL='600bd47c',BOOM='7c7256b3',SHAPE='41bc3bb3')
NONE='00000000ffffffff'
want=lambda p:(p.startswith((SG+'turret/',SG+'dropper/',SG+'support/',SG+'platform/')) or re.match(SG+r'siege_(fortgate_[sml]_t\d|warcamp_gate_t\d|supplygenerator_t\d|capturepoint|claim)\.dynamicslice$',p) or p.startswith('slices/outpostrush/structures/or_turret') or p.endswith('isleofnight/ion_ballista.dynamicslice')) and '/invasion/' not in p
S=load_some(want)
rng=json.load(open(R+'pack/ranged-attacks.json')); DMG=next(t['rows'] for t in rng['damage'] if 'Cannon_Projectile' in t['rows']); ATT={(a['profile'],a['attack']):a for a in rng['attacks']}
HP={}
for l in open(R+'pack/siege-tables.txt'):
    if l.startswith('B\t'):
        g=lambda k:(re.search(r'\b%s: (?:Some\()?"?([^",)]+)'%k,l) or [None,None])[1]
        HP[g('blueprint_id').lower()]=(int(float(g('hp') or 0)),int(float(g('structure_cost_qty1') or 0)),g('structure_cost_ingredient1'))
cls=lambda n:bytes([n]).hex() if n<64 else '%02x%02x'%(0x80|(n&63),n>>6)
mem=lambda i,k,body:'%02x%s%s'%(i,cls(k),body)
class Slice:
    def __init__(s,path):
        s.path=path; s.asset,s.sub,s.root=S[path]; s.all=list(sl.components(s.root))
        own=[x for x in s.all if x[2].t!='afd304e4']; s.all=own
        s.main=next((i for i,n,c,x in own if c.t==T['POS']),own[0][0])
    def of(s,k): return [x for x in s.all if x[2].t==T[k]]
    def one(s,k,rep=True): return next((x for x in s.of(k) if x[3] or not rep),None)
    def idx(s,k): x=s.one(k); return x and x[3]
    def facet(s,x): return dict(xor='%016x'%(int(s.main,16)^int(x[0],16)),component=sl.comp_id(x[2]))
def num(c,name,d=0.0):
    e=c.find(name); return round(e.f,6) if e is not None and e.t=='ea2c3e90' else (e.u if e is not None and e.v else d)
def text(c,name): e=c.find(name); return e.s if e is not None else None
def timers(s): return [dict(component=x,delay_s=num(c,'m_timeDelaySeconds'),on_open=bool(num(c,'m_startDelayOnInit',0))) for i,n,c,x in s.of('EVT') if x]
def slice_named(name):
    name=name.lower(); return next((p for p in S if p.split('/')[-1][:-13]==name),None)
def area(name):
    p=slice_named(name)
    if not p: return None
    s=Slice(p); hit=s.one('VOL',False) or s.one('BOOM',False); dmg=None
    if hit: d=hit[2].find('m_damageData'); dmg=dict(table=text(d,'m_damageDataTable'),row=text(d,'m_damageDataEntry'),base_damage=num(d,'m_baseDamage',0),rate_s=num(d,'m_damageRate'))
    holder=hit or s.of('SHAPE')[0]
    # the explosion's own radius (71ef3ca4), a trigger shape's m_radius or a sphere shape's radius (e24cbff0)
    radii=[e.f for i,n,c,x in s.all if i==holder[0] for e in [c.find('71ef3ca4') if c.t==T['BOOM'] else c.find('3b7c6e5a') if c.t=='e24cbff0' else c.find('m_radius')] if e is not None and e.f>0]
    eff=sorted({e.s for i,n,c,x in s.all for e in c.walk() if e.n==crc('m_effectId') and e.t=='03aaab3f' and e.v})
    if not radii: print('   no radius',p); return None
    return dict(asset=s.asset,ownership_component=s.idx('OWN'),position_component=s.idx('POS'),timers=timers(s),radius_m=round(max(radii),4),once=not s.of('VOL'),damage=dmg,effects=eff)
def projectile(sp):
    p=slice_named(text(sp,'m_ammoId') or ''); a=ATT.get((text(sp,'45ac2337'),text(sp,'b18348c8')))
    if not p or not a: return None
    s=Slice(p); return s,a
def shot(s,a,row): return dict(asset=s.asset,component=s.idx('PRJ'),ranged_attack=a['index'],damage_table_crc=zlib_crc('DamageTable_Structures'),row_index=ROW(row))
import zlib
LOW=[r.lower() for r in DMG]
def ROW(r):
    if (r or '').lower() not in LOW: print('   no damage row',r); return 0
    return LOW.index(r.lower())
def zlib_crc(t): return zlib.crc32(t.lower().encode())
def ammo_heal(s):
    ammo=heal=None
    for i,n,c,x in s.of('COST'):
        a,h=c.find('m_ammoAmount'),c.find('m_amount')
        if a is not None: ammo=a.u
        if h is not None: heal=round(h.f,3)
    return ammo,heal
def weapon(s):
    x=s.one('WPN',False)
    return x and dict(kind=num(x[2],'m_siegeWeaponType',0),xor='%016x'%(int(s.main,16)^int(x[0],16)))
def turret_kind(s):
    t,p=s.one('TUR'),s.one('SPAWN'); T_,P_=t[2],p[2]; d=P_.find('m_damageData')
    ammo,heal=ammo_heal(s); hold=bool(num(T_,'m_holdToFireRepeatedly',0)); a=ATT.get((text(P_,'45ac2337'),text(P_,'b18348c8'))); pr=projectile(P_)
    row=text(d,'m_damageDataEntry'); ar=None; proj=None
    if pr and not hold:
        proj=shot(pr[0],pr[1],row); n=pr[0].path.split('/')[-1][:-13]
        if n.endswith('_projectile'): ar=area(n[:-11]+'_aoe')
    return dict(asset=s.asset,slice=s.path,hold_to_fire=hold,repeat_fire_delay_s=num(T_,'m_repeatFireDelay'),fire_speed_mps=num(T_,'m_fireSpeed'),yaw_max_deg=num(T_,'m_yawAngleMax'),pitch_min_deg=num(T_,'m_pitchAngleMin'),pitch_max_deg=num(T_,'m_pitchAngleMax'),
      heat_capacity=num(T_,'m_heatMeterCapacity'),heat_gain_per_s=num(T_,'m_heatMeterGainRate'),heat_loss_per_s=num(T_,'m_heatMeterLossRate'),heat_loss_delay_s=num(T_,'m_heatLossDelay'),fire_cooldown_s=num(P_,'m_fireCooldown'),gravity_mps2=num(P_,'m_projectileGravity'),
      uses_ammo=bool(num(P_,'m_usesAmmo',0)),max_ammo=num(P_,'m_maxAmmo',0),ammo_refill=ammo,repair_health=heal or 0.0,damage_table=text(d,'m_damageDataTable'),damage_row=row,range_m=round(a['range_m'],3),radius_m=round(a['radius_m'],3),
      turret_facet=s.facet(t),spawner_facet=s.facet(p),projectile=proj,area=ar,ammo_effect=None,weapon=weapon(s))
def hp(s):
    b=s.one('BLD'); name=(text(b[2],'m_structureName') if b else None) or s.path.split('/')[-1][:-13]
    for k in (name,s.path.split('/')[-1][:-13]):
        if k.lower() in HP: return HP[k.lower()]
    return None
IDENT=[[1,0,0],[0,1,0],[0,0,1]]
def blank(s): return place_member([0.0,0.0,0.0],IDENT,s.idx('POS'))
def template(s,kind=None):
    """The states a structure starts with; a place state of zeros that the server overwrites."""
    h=hp(s); 
    if not h: return None
    health,cost,item=h
    if not(s.one('VIT') and s.one('POS') and item): return None
    f=struct.pack('>f',health).hex(); v=s.one('VIT'); m=[blank(s)]
    vit=text(v[2],'9304da38')
    m.append(mem(v[3],15,'01ff'+f+'00000000000b9790c0aee250f80000000000000000ff00'+f+'00003f800000530000%08x01%04x'%(zlib_crc(vit),health&0xffff)))
    for i,n,c,x in s.all:
        if not x: continue
        if c.t==T['DMG']: m.append(mem(x,1528,'01030000000020'))
        elif c.t==T['BLD']: m.append(mem(x,1594,'0107050000010201%02x'%len(item)+item.encode().hex()+'573a918000000000%04x00ffffffff00000033000000000000'%cost))
        elif c.t==T['CON'] and not s.of('GEN'): m.append(mem(x,1755,'01140000000000'))
        elif c.t==T['OBS']: m.append(mem(x,2187,'010100'))
        elif c.t==T['TER']: m.append(mem(x,1746,'010201'))
        elif c.t==T['EVT']: m.append(mem(x,3139,'0103000000'))
        elif c.t==T['DOOR']: m.append(mem(x,2330,'010101'))
        elif c.t==T['EFF']: m.append(mem(x,4236,'080200010100'))
    gate='gate' in s.path
    act=None if gate else next((x for i,n,c,x in s.of('ACT') if x),None)
    row=dict(asset=s.asset,gde_ref=ref('template/'+s.path),card_component=0,interact_component=act,spawner_component=s.idx('SPAWN') if s.of('TUR') else None,ownership_component=s.idx('OWN'))
    if act: m.append(mem(act,2930,'010200000000'))
    if s.of('TUR'):
        row['turret_component']=s.idx('TUR'); m.append(mem(s.idx('SPAWN'),57,'0103%04x00'%num(s.one('SPAWN')[2],'m_maxAmmo',0)))
        m.append(mem(s.idx('TUR'),4276,turret_body(0.0)))
    if s.of('GEN'):
        row['generator_component']=s.idx('GEN'); row['container_component']=s.idx('CON')
    m.sort(key=lambda x:int(x[:2],16)); row['members']=m
    return row
def packed_turn(y):
    """The weapon's facing (`initialOrientation`): the client's packed turn about the up axis. The byte is cut
    off, not rounded, as in the genuine repeater (yaw -0.0873 gives 66 77)."""
    z,w=math.sin(y/2),math.cos(y/2)
    if w<0: z,w=-z,-w
    b=lambda v:'%02x'%max(0,min(255,int((v+2**-.5)/0.0055459356)))
    if abs(z)<1e-6: return '6e'
    if w>=abs(z): return '66'+b(z)
    return '%02x'%(0x46|(z<0))+b(w)
def turret_body(y): return '017f'+'00'*6+packed_turn(y)+'00'*20+'ffffffff0000'
def ref(name):
    # A made-up id (retail's level ids are not in the game files): stable, one per thing.
    return hashlib.md5(('phallonworld/war/'+name).encode()).hexdigest()
def structure_kind(s):
    r=dict(asset=s.asset,slice=s.path,template=template(s),template_inferred=True,trigger=None,use_timers=[],drop=None,area=None,use_interact=None,gate=None,weapon=weapon(s))
    n=s.path.split('/')[-1][:-13]
    if s.of('SPAWN') and not s.of('TUR'):          # a fire barrel dropper
        t=next((x for x in s.of('TRIG') if 'DropFlameBarrel' in x[1]),None); p=s.one('SPAWN'); pr=projectile(p[2]); pour=next((x for x in s.of('EVT') if x[1]=='ProjectileSpawnDelay'),None)
        if t: r['trigger']=s.facet(t)
        r['use_interact']=next((x for i,nn,c,x in s.of('ACT') if x and nn=='Interact' and 'DropFlameBarrel' in str(flat(c))),None)
        if pr and pour:
            q,a=pr; r['drop']=dict(projectile=shot(q,a,text(p[2].find('m_damageData'),'m_damageDataEntry')),ownership_component=q.idx('OWN'),gravity_mps2=num(p[2],'m_projectileGravity'),spawner_facet=s.facet(p),pour=dict(component=pour[3],delay_s=num(pour[2],'m_timeDelaySeconds')))
            r['area']=area(q.path.split('/')[-1][:-13].replace('_projectile','_aoe'))
    if 'hornofresilience' in n:
        t=next((x for x in s.of('TRIG') if x[1].startswith('OnInteract')),None) or next(iter(s.of('TRIG')),None)
        if t: r['trigger']=s.facet(t)
        r['use_timers']=[dict(component=x,delay_s=num(c,'m_timeDelaySeconds')) for i,nn,c,x in s.of('EVT') if nn=='BlowDelay']; r['area']=area(n+'_aoe')
        r['use_interact']=s.idx('ACT')
    if 'gate' in n:
        g=s.root.find('m_slicePhysicalGridRadius'); rd=next((x for x in s.of('EVT') if x[1]=='RepairDelay'),None)
        door=next((x for i,nn,c,x in s.of('ACT') if 'OtherSideOfDoor' in str(flat(c))),None)
        r['gate']=dict(physical_radius_m=round(g.f,3) if g is not None else None,repair_delay=rd and dict(component=rd[3],delay_s=num(rd[2],'m_timeDelaySeconds'),on_open=False),door_interact=door)
    return r
def place_member(p,m,component):
    import importlib.util
    return PLACE(p,TOQ(m),component)
src=open(R+'make-town-stations.py').read(); ns={'struct':struct,'math':math}; exec(src[src.index('def to_quat'):src.index('caps={}')],ns); PLACE,TOQ=ns['place'],ns['to_quat']
def socket_slice(name):
    """INFERRED: the walls' sockets start with a mix of weapons; a socket over a gate drops barrels."""
    g=name.split('_')[0].upper(); t=TIER
    if g[1:2]=='G': return SG+'dropper/dropper_t%d_firebarrel.dynamicslice'%t
    if g[0]=='C': return SG+'support/support_t%d_hornofresilience.dynamicslice'%t
    return SG+'turret/turret_t%d_%s.dynamicslice'%(t,{'2':'ballista','3':'explosivelauncher'}.get(g[-1],'repeater'))
def main():
    kinds=[];turrets=[];K={}
    for p in sorted(S):
        n=p.split('/')[-1][:-13]
        if n.endswith(('_projectile','_aoe')) or n in('siege_capturepoint','siege_claim','platform_base'): continue
        s=Slice(p)
        if s.of('TUR') and s.of('SPAWN'): turrets.append(turret_kind(s))
        if re.search(r'(turret|dropper|support|platform)_t\d|siege_supplygenerator|_gate_t|fortgate|or_turretfire',n): K[p]=structure_kind(s); kinds.append(K[p])
    cp,cl=Slice(SG+'siege_capturepoint.dynamicslice'),Slice(SG+'siege_claim.dynamicslice')
    L=layouts()['layouts']; F=capitals('siege_fort_'); W=capitals('siege_warcamp'); forts=[]
    for path,rows in sorted(L.items()):
        town=path.split('siege_fort_')[-1].split('.')[0].split('_')[0]
        if town not in TERRITORY: continue
        key=next((k for k in F if k.replace('.dynamicslice','').startswith('siege_fort_'+town)),None)
        if not key: print('no place for',town); continue
        at,turn,_=F[key][0]; frame=[512.0*(at[0]//512),512.0*(at[1]//512),512.0,512.0]; inside=lambda p:frame[0]<=p[0]<frame[0]+512 and frame[1]<=p[1]<frame[1]+512
        camp=min((math.dist(p,at),p) for l in W.values() for p,_,_ in l if inside(p))[1]
        points=[];structures=[];majors=[];home=[]
        for e in rows:
            if not e['transforms']: continue
            name=(e['name'] or '').strip(); p,m=world(at,turn,e['transforms'][0]); refs=' '.join(e['refs']+[bytes.fromhex(x).decode('latin1').lower() for x in e['raw']])
            def structure(sp,name):
                t=K[sp]['template']; q=dict(t); s=Slice(sp); pos=s.idx('POS'); q['gde_ref']=ref('%s/%s/%s'%(town,name,[round(v,1) for v in p]))
                tur=mem(s.idx('TUR'),4276,'') if s.of('TUR') else None
                q['members']=[place_member(p,m,pos) if x.startswith(mem(pos,13,'')) else tur+turret_body(yaw(m)) if tur and x.startswith(tur) else x for x in t['members']]
                q.update(place=[round(v,4) for v in p],yaw=round(yaw(m),6),side=2); structures.append(q); return q
            if 'siege_capturepoint' in refs or name=='Claim' and 'siege_claim' in refs:
                claim=name=='Claim'; s=cl if claim else cp; n=4 if claim else {'Front':1,'Right':2,'Left':3}[name]; g=ref('%s/point%d'%(town,n)); c=s.one('CAP')
                points.append(dict(number=n,asset=s.asset,gde_ref=g,facet='%016x'%((int.from_bytes(bytes.fromhex(g)[:8],'little')+int(sl.comp_id(c[2]),16))%2**64),place=[round(v,4) for v in p],kind=6 if claim else 4,position=place_member(p,m,s.idx('POS')),card_component=0,position_component=s.idx('POS'),ownership_component=s.idx('OWN'),point_component=c[3]))
            elif 'defensesocket' in refs and name.endswith('DefenseSocketSpawner'): structure(socket_slice(name),name)
            elif name.endswith('Gate_DESTRUCT'):
                size={'F':'l','S':'m','B':'s'}[name[0]]; g=structure(SG+'siege_fortgate_%s_t%d.dynamicslice'%(size,TIER),name); majors.append(dict(gde_ref=g['gde_ref'],kind=5+len(majors)))
            elif re.fullmatch(r'Generator\d',name): structure(SG+'siege_supplygenerator_t%d.dynamicslice'%TIER,name)
            elif name.startswith('Fort_RespawnPoint') or re.match(r'SpawnPoint (Gate|Ramparts)',name): home.append(p)
        home=home or [next(q['place'] for q in points if q['number']==4)]
        d=min(home,key=lambda p:math.dist(p,at))
        points.sort(key=lambda q:q['number'])
        forts.append(dict(territory=TERRITORY[town],ledger='game files, '+town,frame=frame,arrivals=[dict(side=1,position=[round(v,3) for v in camp]),dict(side=2,position=[round(v,3) for v in d])],
          siege=SIEGE(town),points=points,structures=structures,major_structures=majors))
        print(town,TERRITORY[town],'points',[q['number'] for q in points],'structures',len(structures),'gates',len(majors),'camp %.0f m'%math.dist(camp,at),'home',len(home),'%.0f m'%math.dist(d,at))
    out=dict(forts=sorted(forts,key=lambda f:f['territory']),turret_kinds=turrets,structure_kinds=kinds,level_droppers=[],encounter_turrets=encounter(turrets))
    check(out); json.dump(out,open(sys.argv[1],'w'),indent=1)
    print(len(forts),'forts',len(turrets),'turret kinds',len(kinds),'structure kinds',sum(k['template'] is not None for k in kinds),'with a template')
def SIEGE(town):
    s=json.load(open(R+'pack/siege-data.json')) if os.path.exists(R+'pack/siege-data.json') else dict(asset='0'*32,state_component=2)
    return dict(asset=s['asset'],gde_ref=ref(town+'/siege'),card_component=0,state_component=s['state_component'])
def encounter(turrets):
    out=[]
    for k in turrets:
        if k['slice'].endswith('ion_ballista.dynamicslice'):
            k['ammo_effect']='Raid_IoN_Balista_Bolt'; s=Slice(k['slice'])
            pos=s.idx('POS'); m=[blank(s),mem(s.idx('SPAWN'),57,'0103%04x00'%k['max_ammo']),mem(s.idx('TUR'),4276,turret_body(0.0))]
            for i,n,c,x in s.all:
                if x and c.t==T['EVT']: m.append(mem(x,3139,'0103000000'))
            m.sort(key=lambda x:int(x[:2],16))
            out.append(dict(asset=s.asset,gde_ref=ref('ion_ballista'),card_component=0,turret_component=s.idx('TUR'),interact_component=s.idx('ACT'),spawner_component=s.idx('SPAWN'),ownership_component=s.idx('OWN'),members=m))
    return out
def check(o):
    """The genuine rows of the source's tests, field by field."""
    src=open(R+'../source/bins/sim/src/world/turrets.rs').read(); i=src.index('"turret_kinds": [',src.index('pub(crate) const TABLE')); t=json.loads('{'+src[i:src.index('}"#;',i)]+'}')['turret_kinds']; bad=0;seen=0
    src=open(R+'../source/crates/nw-content/src/war_forts.rs').read(); i=src.index('const USE_TABLE_KINDS'); u=json.loads('{'+src[src.index('"structure_kinds"',i):src.index('}"#;',i)]+'}')['structure_kinds']; i=src.index('const VAT_KINDS'); u+=json.loads(src[src.index('{"forts"',i):src.index('}"#;',i)]+'}')['structure_kinds'][:1]
    def cmp(where,g,m):
        nonlocal bad,seen
        if isinstance(g,dict):
            for k,v in g.items():
                if k in('slice','template','template_inferred'): continue
                cmp(where+'.'+k,v,(m or {}).get(k))
        elif isinstance(g,list) and g and isinstance(g[0],dict):
            for a,b in zip(g,m or [{}]*len(g)): cmp(where,a,b)
        else:
            seen+=1
            if g!=m and not(isinstance(g,(int,float)) and isinstance(m,(int,float)) and abs(g-m)<1e-3) and not re.fullmatch('0{12,}[1-9a-f]',str(g)): bad+=1; print('  DIFFERS',where,'genuine',g,'ours',m)
    for name,G,M in(('turret',t,o['turret_kinds']),('structure',u,o['structure_kinds'])):
        for g in G:
            m=next((x for x in M if x['asset']==g['asset']),None); cmp(name+' '+g['slice'].split('/')[-1],g,m or {})
    assert turret_body(-0.08727877)=='017f00000000000066770000000000000000000000000000000000000000ffffffff0000'
    print('checked against genuine rows:',seen,'values,',bad,'differ')
main()

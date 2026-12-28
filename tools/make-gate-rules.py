#!/usr/bin/env python3
"""make-gate-rules.py <dungeon-gates.json> <expedition_scripts.rs> <out>   (after state-timelines.py, which names what each state plays)
1. Switches that expedition tasks count start usable (4) and become used (8) when one player uses them.
2. Doors with an azoth seal of their own (gatherable Dungeon_AzothSeal or Dungeon_FirstLight_AzothSeal, with an interact) start closed and
   open when one player opens them with the azoth staff (the user's rule, 2026-12-24).
3. LINKS: what one switch opens besides itself. Amrine (user, 2026-12-24): ONE player on the plate at the bridge draws it out, not three on three.
4. Exits (portalstone objects without a gatherable): they come when the nearest encounter (80 m, 30 m up or down) succeeds. One without such an
   encounter, or beside one that only mutated runs have, gets no rule: the server shows it from the start, so nobody is locked in.
5. Doors that the fall of the boss opens (BOSS_DOORS). The slice names the achievement (`12A_Gawain_Defeated`), and its opening is a timeline of the
   client that plays on the change alone: sent open from the start they looked shut, and the crown behind them was not found (live 2026-12-26 02:47 UTC).
Every other gate keeps the server's default: open from the start, so no run is blocked. Inferred: no retail capture stands behind these rules."""
import json, math, re, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import slicelib as L
LINKS = {'amrinedungeon': {'LightBridge': 'PressureGlyph', 'VestibuleGlyphDoor': 'PressureGlyphVestibule'}}
# 6. Expedition chests that open with an event, plates that work only after events (the user, 2026-12-26). A chest not named here is open from the start.
USED, WON = (lambda n: {"switch_used": {"switch": n}}), (lambda n: {"encounter_succeeded": {"encounter": n}})
CHESTS = {'amrinedungeon': {'LockedChest_Vestibule': USED('PressureGlyphVestibule'), 'LockedChest_Foreman': WON('EncounterChamber'), 'LockedChest_Simon': WON('EncounterBoss')}}
PLATES = {'amrinedungeon': {n: [WON('EncounterVestibule'), USED('PressureGlyphVestibule')] for n in ('PressureGlyph', 'PressureGlyph2', 'PressureGlyph3')}}
BOSS_DOORS = {'swapslice_gawains_door'}
SEALS = {'Dungeon_AzothSeal', 'Dungeon_FirstLight_AzothSeal'}
gates, script, out = sys.argv[1:4]
used = set(re.findall(r'used\(\s*\d+,\s*"([^"]+)"', open(script).read()))
starts = set(re.findall(r'starts_with_use\(\s*"([^"]+)",\s*"[^"]+",\s*"([^"]+)"', open(script).read()))   # objects that start an encounter of one expedition (USE_STARTS)
slices = L.load(L.R + 'pack/gate-slices.jsonl'); kinds = {}
for path, (_, _, root) in slices.items():
    for _, name, c, index in L.components(root):
        if c.t == '0b382af4' and name and index and path not in kinds:
            e = c.kid('m_gatherableEntryId'); kinds[path] = e.s if e else ''
levels, doors, linked, exits = [], [], [], []
scripts = json.load(open(os.path.join(os.path.dirname(os.path.abspath(gates)), 'dungeon-scripts.json')))['game_modes']
for level in json.load(open(gates))['levels']:
    sets, names = [], set(); stem_of = level['script_slice'].split('/')[-1].replace('.dynamicslice', ''); links = LINKS.get(stem_of, {})
    all_names = {g['name'] for g in level['gates']}
    chests, plates = CHESTS.get(stem_of, {}), PLATES.get(stem_of, {})
    assert set(chests) | set(plates) <= all_names, stem_of
    assert set(links) | set(links.values()) <= all_names, stem_of
    for g in level['gates']:
        stem = g['slice'].split('/')[-1].replace('.dynamicslice', '')
        if 'portalstone' in stem and not g.get('gatherable_component') and g.get('interact_component') and g['name'] not in names:
            near = [sorted((math.dist(e['position'][:2], g['position'][:2]), e['name']) for e in scripts.get(m, {}).get('encounters', [])
                           if math.dist(e['position'][:2], g['position'][:2]) < 80 and abs(e['position'][2] - g['position'][2]) < 30) for m in level['game_modes']]
            bosses = {n[0][1] if n else None for n in near}; boss = bosses.pop() if len(bosses) == 1 else None
            if boss and not boss.startswith('Mut'):
                names.add(g['name']); sets.append({"gate": g['name'], "entry": "absent", "rules": [{"when": {"encounter_succeeded": {"encounter": boss}}, "then": "spawn"}]})
            else: boss = None
            exits.append((level['game_modes'][0], g['name'], boss or 'from the start'))
        if not g.get('gatherable_component') or g['name'] in names: continue
        if g['name'] in chests:
            names.add(g['name']); sets.append({"gate": g['name'], "entry": {"present": {"state": 128}},
                "rules": [{"when": chests[g['name']], "then": {"set": {"state": 4, "timeline": None}}}]})
            continue
        if stem in BOSS_DOORS:
            bosses = [e['name'] for m in level['game_modes'] for e in scripts[m]['encounters'] if e['name'].startswith('EncounterBoss')]
            names.add(g['name']); sets.append({"gate": g['name'], "entry": {"present": {"state": 4}},
                "rules": [{"when": {"encounter_succeeded": {"encounter": b}}, "then": {"set": {"state": 8, "timeline": None}}} for b in bosses]})
            continue
        expedition = any(m.startswith('Dungeon') for m in level['game_modes'])
        door = expedition and g.get('interact_component') and kinds.get(g['slice']) in SEALS and ('gate' in stem or 'door' in stem)
        switch = links.get(g['name']) or (g['name'] if door or ((stem in used or any((m, stem) in starts for m in level['game_modes'])) and g.get('interact_component')) else None)
        if not switch: continue
        play = next((t['name'] for t in g['timelines'] if t.get('plays_in') == 8), None)
        if door: doors.append((level['game_modes'][0], g['name'], play))
        if g['name'] in links: linked.append((g['name'], switch, play))
        names.add(g['name'])
        waits = plates.get(g['name'])
        sets.append({"gate": g['name'], "entry": {"present": {"state": 128 if waits else 4}},
                     "rules": ([{"when": waits[0], "and": waits[1:], "then": {"set": {"state": 4, "timeline": None}}}] if waits else []) + [{"when": {"switch_used": {"switch": switch}}, "then": {"set": {"state": 8, "timeline": play}}}]})
    if sets:
        levels.append({"script_slice": level['script_slice'], "ledgers": ["inferred: make-gate-rules.py"], "gates": sets})
json.dump({"source": "inferred from the expedition task lists, the azoth seals and the user's rules (make-gate-rules.py), no retail capture", "levels": levels}, open(out, 'w'), indent=1)
print(len(levels), 'levels,', sum(len(l['gates']) for l in levels), 'rules')
for d in doors: print('  staff door', *d)
for d in linked: print('  linked', *d)
for d in exits: print('  exit', *d)

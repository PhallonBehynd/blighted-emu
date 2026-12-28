"""Adds the status effects member (class 4236, empty map) to each row of mobs/mob-prefabs.json, so
an enemy shows its effect icons. The component number comes from the creature's own slice; a
creature with none, or with more than one, stays as it is. Args: <in> <out>"""
import json, os, sys
import os; R=os.environ.get('SERVER_ROOT','.')+'/'; EFF='5c822d39e3ca73f07ab5922457e9cc9c'
c=json.load(open(os.environ.get('CREATURES',R+'recovered/')+'creatures.json')); rows=json.load(open(sys.argv[1])); n=left=0
for r in rows:
    r['first_members']=[m for m in r['first_members'] if m['class']!=4236]
    at=[i for t,i in c.get(r['asset'],{'components':[]})['components'] if t==EFF and i]
    if len(at)!=1 or at[0] in {m['component'] for m in r['first_members']}: left+=1; continue
    r['first_members']=sorted(r['first_members']+[dict(component=at[0],**{'class':4236},body='080200010100')],key=lambda m:m['component']); n+=1
json.dump(rows,open(sys.argv[2],'w')); print(n,'rows with the effects member;',left,'left as they were')

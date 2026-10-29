import json,sys,re
# list named nodes (meshes/transformNodes) with world-ish position (parent chain applied: translation+rotation(y only approx)+scaling)
f=sys.argv[1]; pat=re.compile(sys.argv[2]) if len(sys.argv)>2 else None
d=json.load(open(f))
nodes={}
for kind in ['meshes','transformNodes']:
    for n in d.get(kind,[]) or []:
        nodes[n.get('id') or n.get('name')]=n
names=[n.get('name') for n in nodes.values()]
print(f, len(nodes), 'nodes')
for n in nodes.values():
    nm=n.get('name','')
    if pat and not pat.search(nm): continue
    print(nm, 'pos',n.get('position'),'rot',n.get('rotation') or n.get('rotationQuaternion'),'scl',n.get('scaling'),'parent',n.get('parentId'))

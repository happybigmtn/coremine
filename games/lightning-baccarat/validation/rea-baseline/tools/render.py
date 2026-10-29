"""Render cadence-bands.json as the Markdown tables in the README (median [min-max] n per device)."""
import json, sys
C = json.load(open(sys.argv[1]))
P = C['profiles']['normal']; devs = [d for d in ('desktop', 'portrait', 'small') if d in P]
names = {'desktop': 'Desktop 1440x900', 'portrait': 'Phone portrait 390x844', 'small': 'Desktop 1024x768'}
rows = {}
for d in devs:
    for b in P[d]['beats']:
        rows.setdefault((b['cue'], b['beat'], b['branch'], b['anchor']), {})[d] = b['observed']
print('| Cue | Beat (anchor) | Branch | ' + ' | '.join(names[d] for d in devs) + ' |')
print('|---|---|---|' + '---|' * len(devs))
for (cue, beat, br, anc), v in rows.items():
    cells = [f"{round(v[d]['median'])} [{round(v[d]['min'])}–{round(v[d]['max'])}] {v[d]['n']}" if d in v else '—' for d in devs]
    print(f'| {cue} | {beat} ({anc}) | {br} | ' + ' | '.join(cells) + ' |')

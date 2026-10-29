#!/usr/bin/env python3
"""Compact HUD box, type and colour tables from CM-40 still layout records.

python3 layout_summary.py EVIDENCE_DIR OUT.json
For each named still: the viewport, the canvas box and backing size, the
wrapper bar, every key HUD role's first visible box, and the distinct type
styles (family, size, weight, tracking, transform, colour) of visible text.
"""
import json, os, sys, glob
ev, out = sys.argv[1], sys.argv[2]
KEY = ['table-name', 'table-limits', 'bet-limits_pin-button', 'recent-number', 'volume-button', 'settings-button', 'help-button', 'fullscreen-button',
       'balance-label', 'balance-label-title', 'balance-label-value', 'total-bet-label', 'total-bet-label-title', 'total-bet-label-value',
       'balance-label-one-line', 'balance-title', 'balance-value', 'total-bet-title', 'total-bet-value',
       'dropdown-button', 'favorite-bets-button', 'statistics-button', 'autoplay-button', 'racetrack-button', 'menu-button',
       'winning-message-wrapper', 'winning-number-container', 'winning-border', 'winning-number', 'left-neighbor', 'right-neighbor',
       'winning-message-amount-label', 'win-amount', 'rebet-repeat', 'rebet-double', 'tooltip', 'desktop-drawer-right', 'bet-limits-inner-container']
res = {}
for f in sorted(glob.glob(os.path.join(ev, '*', 'stills', '*.layout.json'))):
    d = json.load(open(f)); name = os.path.relpath(f, ev).replace('.layout.json', '')
    g = d['game']; els = g['elements']
    roles = {}
    for e in els:
        r = e['role']
        if r in KEY and r not in roles:
            s = e['style']
            roles[r] = {'box': e['box'], 'text': e['text'][:40], 'font': s['font'].split(',')[0], 'size': s['size'], 'weight': s['weight'], 'tracking': s['tracking'], 'color': s['color'], 'bg': s['bg'], 'radius': s['radius'], 'border': s['border']}
    recents = [e for e in els if e['role'] == 'recent-number']
    if recents:
        xs = [e['box'][0] for e in recents]; xe = [e['box'][0] + e['box'][2] for e in recents]
        roles['recent-strip'] = {'count': len(recents), 'box': [min(xs), recents[0]['box'][1], round(max(xe) - min(xs), 1), recents[0]['box'][3]], 'newest_box': recents[0]['box'], 'others_width': recents[1]['box'][2] if len(recents) > 1 else None}
    types = {}
    for t in g.get('texts', []):
        k = (t['font'], t['size'], t['weight'], t['tracking'], t['transform'], t['color'])
        types.setdefault(k, []).append(t['text'])
    wrap = d['wrapper']
    bar = next((e for e in wrap['elements'] if 'top-bar' == e['cls'].split(' ')[0]), None)
    res[name] = {'png_sha256': d['png']['sha256'], 'viewport': wrap['viewport'], 'game_viewport': g['viewport'], 'canvas': g['canvases'], 'wrapper_bar': bar and {'box': bar['box'], 'bg': bar['style']['bg'], 'font': bar['style']['font'].split(',')[0]},
                 'roles': roles, 'type_styles': [{'font': k[0], 'size': k[1], 'weight': k[2], 'tracking': k[3], 'transform': k[4], 'color': k[5], 'examples': v[:4], 'count': len(v)} for k, v in sorted(types.items(), key=lambda kv: -float(kv[0][1].rstrip('px')))]}
json.dump(res, open(out, 'w'), indent=1)
print(len(res), 'stills')

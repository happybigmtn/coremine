#!/usr/bin/env python3
"""layout_summary.py OUT.json LAYOUT_JSON... -- the layout metrics this campaign cites, per still.

For each *.layout.json (layout.mjs): viewport, canvas box and backing (render scale), the boxes of the named HUD
roles (CSS px of the game document), each box's share of the viewport, the type scale (font size / weight /
spacing / transform) and colour of the text roles, and derived proportions (board width share, bet spot aspect,
chip diameter, SPIN diameter)."""
import json, sys, os, re
KEY = ['table-name', 'table-limits', 'bet-limits_pin-button', 'history-statistic-row', 'top-right-corner', 'volume-button', 'settings-button', 'help-button', 'fullscreen-button',
       'status-text', 'betting-grid-container', 'bet-spot-01', 'bet-spot-02', 'bet-spot-05', 'bet-spot-10', 'bet-spot-20', 'bet-spot-40', 'bet-on-all-button',
       'chip-stack', 'chip', 'selected-chip', 'undo-button', 'double-button', 'spin-button', 'spin-button-label', 'balance-label', 'balance-label-title', 'balance-label-value',
       'total-bet-label', 'total-bet-label-title', 'total-bet-label-value', 'dropdown-button', 'speed-mode-button', 'menu-button', 'autoplay-button', 'chip-value']
out = {}
for f in sys.argv[2:]:
    L = json.load(open(f)); vw, vh = L['viewport']
    roles = {}
    for r in L['roles']:
        if r['role'] in KEY and r['role'] not in roles: roles[r['role']] = r
    cv = L['canvas'][0] if L['canvas'] else None
    rec = {'viewport': L['viewport'], 'page': L.get('page'), 'frame_offset': L.get('frame_offset'), 'dpr': L['dpr'],
           'canvas': cv, 'render_scale': round(cv['backing'][0] / cv['box'][2], 3) if cv else None, 'roles': {}}
    for k, r in roles.items():
        x, y, w, h = r['box']
        rec['roles'][k] = {'box': r['box'], 'share': [round(w / vw, 3), round(h / vh, 3)], 'centre': [round((x + w / 2) / vw, 3), round((y + h / 2) / vh, 3)], 'text': r['text'][:40], 'font': r['font'], 'color': r['color'], 'bg': r['bg'], 'radius': r['radius']}
    g = roles.get('betting-grid-container'); s1 = roles.get('bet-spot-01'); ch = roles.get('chip'); sp = roles.get('spin-button')
    rec['derived'] = {
        'board_width_share': round(g['box'][2] / vw, 3) if g else None, 'board_height_share': round(g['box'][3] / vh, 3) if g else None,
        'board_top_share': round(g['box'][1] / vh, 3) if g else None,
        'bet_spot_aspect': round(s1['box'][2] / s1['box'][3], 2) if s1 else None, 'bet_spot_px': s1['box'][2:] if s1 else None,
        'chip_diameter_px': ch['box'][2] if ch else None, 'spin_diameter_px': sp['box'][2] if sp else None,
        'canvas_share': [round(cv['box'][2] / vw, 3), round(cv['box'][3] / vh, 3)] if cv else None,
    }
    out[os.path.basename(f).replace('.layout.json', '')] = rec
json.dump(out, open(sys.argv[1], 'w'), indent=1)
for k, v in out.items(): print(k, v['viewport'], 'render', v['render_scale'], v['derived'])

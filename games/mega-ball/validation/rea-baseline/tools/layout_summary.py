#!/usr/bin/env python3
"""layout_summary.py OUT.json STILL_JSON... -- HUD boxes, type and colour roles from act.mjs dumps.

Each act.mjs dump lists every visible data-role element as [role, x, y, w, h, font-size, font-weight,
color, background, text] in the game frame's CSS px (frame offset in 'off'). For each still we keep the
first box of each key role, its share of the viewport, and the type and colour it is drawn with.
"""
import json, os, sys

KEY = ['game-3D-canvas', 'top-left-corner', 'table-name', 'table-limits', 'top-right-corner', 'volume-button', 'settings-button',
       'help-button', 'fullscreen-button', 'menu-button', 'bet-panel', 'buy-card-button-1', 'buy-card-button-10',
       'buy-card-button-25', 'buy-card-button-100', 'rng-undo-button', 'bet-control', 'bet-stake-amount', 'bet-stake-decrease',
       'bet-stake-increase', 'rng-play-button', 'rng-repeat-button', 'multi-button', 'cards-counter', 'balance-label',
       'balance-label-value', 'balance-value', 'total-bet-label', 'total-bet-label-value', 'total-bet-value', 'bottom-right-corner',
       'dropdown-button', 'autoplay-button', 'desktop-right-panel', 'balls-container', 'multiplier', 'cards-container',
       'bingo-card-container', 'money-balls', 'bingo-ball', 'expected-balls-container', 'total-win-container', 'power-ball',
       'game-result', 'win-message', 'badge', 'desktop-drawer-left', 'tooltip', 'popup', 'refresh-selected-card', 'table-bottom-info']

out_path, *paths = sys.argv[1:]
res = {}
for p in paths:
    d = json.load(open(p))
    W, H = d['w'], d['h']
    roles = {}
    for e in d['o']:
        r = e[0]
        if r in KEY and r not in roles:
            x, y, w, h = e[1:5]
            roles[r] = {'x': x, 'y': y, 'w': w, 'h': h, 'share_w': round(w / W, 3), 'share_h': round(h / H, 3),
                        'font': f'{e[5]} {e[6]}', 'color': e[7], 'background': e[8], 'text': e[9] or None}
    res[os.path.relpath(p, os.path.dirname(os.path.dirname(p)))] = {'viewport': [W, H], 'frame_offset': d.get('off'), 'roles': roles}
json.dump(res, open(out_path, 'w'), indent=1)
print(out_path, len(res), 'stills')

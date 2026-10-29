import json, sys
d = json.load(open(sys.argv[1])); outdir = sys.argv[2]
LABEL = {'betting_dealing_insurance_payout': 'Betting / Dealing / Insurance / Payout pose', 'dealer': 'Dealer pose (hole card, dealer draws)', 'seat2': 'Seat pose, centre seat 2 (decision)', 'seat0': 'Seat pose, seat 0 (decision)'}
for res in ('1440x810', '1024x576'):
    W, H = map(int, res.split('x'))
    for cn in ('betting_dealing_insurance_payout', 'dealer', 'seat2'):
        px = d['views'][res][cn]['px']; sz = d['sizes'][res][cn]
        poly = ' '.join(f'{x},{y}' for x, y in sz['felt_hull_px']); rim = ' '.join(f'{x},{y}' for x, y in sz['table_rim_hull_px'])
        el = []
        mw, mh = sz['main_spot_px_wh']; sw, sh = sz['side_spot_px_wh']
        for l in range(5):
            x, y = px[f'seat{l}_main']; el.append(f'<ellipse cx="{x}" cy="{y}" rx="{mw/2}" ry="{mh/2}" class="spot"/><text x="{x}" y="{y+4}" class="t">S{l}</text>')
            for k in ('pp', '213'):
                x2, y2 = px[f'seat{l}_{k}']; el.append(f'<ellipse cx="{x2}" cy="{y2}" rx="{sw/2}" ry="{sh/2}" class="side"/>')
        x, y = px['dealer_cards_seat5']; el.append(f'<rect x="{x-30}" y="{y-20}" width="60" height="40" class="dealer"/><text x="{x}" y="{y+4}" class="t">dealer</text>')
        for k, v in px.items():
            if k.startswith('chiprack'): el.append(f'<circle cx="{v[0]}" cy="{v[1]}" r="4" class="rack"/>')
            if k.startswith('gamebutton_dummy') and k.endswith(('0', 'l')): el.append(f'<circle cx="{v[0]}" cy="{v[1]}" r="{sz["decision_button_frame_px_wh_scale1"][0]/2*0.6}" class="btn"/>')
        x, y = px['chip_selector_center']; el.append(f'<circle cx="{x}" cy="{y}" r="5" class="chip"/><text x="{x}" y="{y-10}" class="t">chip selector</text>')
        html = f'''<!doctype html><meta charset=utf-8><style>html,body{{margin:0;background:#11161c}}svg{{display:block}}
.felt{{fill:#1d4d3a;stroke:#3c8f6c;stroke-width:2}}.rim{{fill:#3a2a1c;stroke:#6b4e33}}.spot{{fill:none;stroke:#f2e6c9;stroke-width:2}}.side{{fill:none;stroke:#c9b98f;stroke-width:1.5;stroke-dasharray:4 3}}
.dealer{{fill:none;stroke:#9fd3ff;stroke-width:2}}.rack{{fill:#d9a441}}.btn{{fill:none;stroke:#ff9f6b;stroke-width:2}}.chip{{fill:#ffd36b}}.t{{fill:#fff;font:12px sans-serif;text-anchor:middle}}.cap{{fill:#cfd8e3;font:14px sans-serif}}</style>
<svg width="{W}" height="{H}" viewBox="0 0 {W} {H}"><polygon points="{rim}" class="rim"/><polygon points="{poly}" class="felt"/>{''.join(el)}
<text x="12" y="20" class="cap">EDGE measurement schematic (not reference pixels): {LABEL[cn]} at {res}; felt {sz['felt']['share_of_frame']*100:.0f}% of frame; anchors projected from the reference client's camera constants and table geometry</text></svg>'''
        open(f'{outdir}/{cn}-{res}.html', 'w').write(html)
print('ok')

"""Per-round beats of the Lightning Baccarat reference from one session.json (rounds.mjs output).

Usage: analyse.py SESSION_DIR > rounds.jsonl

Every time is in ms from the round's commit (the DEAL press, the input's epoch stamp). Sources:
- DOM beats from the observer's role log (`r:<data-role>` = "opacity|top,left,width|text"),
- 3D beats from its scene log: `camTarget` (the camera manager's named target, "a>b" while flying),
  `cam` (alpha,beta,radius,target xyz,fov), and `m:<mesh>` (absolute positions of live meshes).
Lightning cards are card meshes in the tombstone plane (z > 0.5); table cards lie at z < 0.35.
Nothing here is inferred from pixels; the screencast is only used for the contact sheets.
"""
import json, re, sys
from collections import defaultdict

VAL = {'A': 1, 'T': 0, 'J': 0, 'Q': 0, 'K': 0}
def card_value(cid):
    r = cid[:-1]
    return VAL.get(r, 0 if r == '10' else int(r) if r.isdigit() else 0)

def parse_pos(v):
    if not v: return None
    p = v.split(';')[0].split('@')[0]
    try: return tuple(float(x) for x in p.split(','))
    except ValueError: return None

def analyse(d):
    log = d['obsLog']
    commits = [x for x in d['inputs'] if x.get('label') == 'deal']
    out = []
    for i, cm in enumerate(commits):
        t0 = cm['t']; t1 = commits[i + 1]['t'] if i + 1 < len(commits) else float('inf')
        rec = next((r for r in d['rounds'] if r.get('commit') == t0), {})
        ev = [(t - t0, k, v) for t, k, v in log if t0 - 50 <= t < t1 - 50]
        b = {'round': rec.get('round'), 'device': d.get('device'), 'error': rec.get('error'), 'book': rec.get('book'),
             'balanceBefore': rec.get('balanceBefore'), 'balanceAfter': rec.get('balanceAfter')}
        def first(pred):
            for t, k, v in ev:
                if pred(k, v): return round(t)
            return None
        op = lambda v: float(v.split('|')[0]) if v else 0.0
        HUD = 'r:spin-button'  # the DEAL/REBET button: leaves and returns with the bet HUD on every layout
        # DOM
        b['hud_out_end'] = first(lambda k, v: k == HUD and v is None)
        b['hud_out_start'] = next((round(t) for t, k, v in ev if k == HUD and v and op(v) < 1.0 and b['hud_out_end'] is not None and t <= b['hud_out_end']), None)
        b['roads_out_end'] = first(lambda k, v: k == 'r:roads-layout' and v is None)
        b['result_banner'] = first(lambda k, v: k in ('r:winning-message-wrapper', 'r:game-result-winner') and v)
        b['win_banner'] = first(lambda k, v: k == 'r:winning-message-amount-label' and v and 'WIN' in v)
        b['banner_full'] = first(lambda k, v: k == 'r:game-result-winner' and v and op(v) >= 1.0)
        wt = [v for t, k, v in ev if k == 'r:game-result-winner' and v]
        b['winner'] = wt[0].split('|', 2)[2] if wt else None
        wa = [v for t, k, v in ev if k == 'r:winning-message-amount-container' and v]
        b['win_amount'] = wa[0].split('|', 2)[2].split(' ')[0] if wa else None
        b['last_win_label'] = first(lambda k, v: k == 'r:total-bet-label-title' and v and 'LAST WIN' in v)
        bal = [(round(t), v) for t, k, v in ev if k == 'balance']
        b['credit'] = bal[0][0] if bal and bal[0][0] > 1000 else None
        b['banner_out'] = None
        if b['result_banner'] is not None:
            b['banner_out'] = first(lambda k, v: k == 'r:winning-message-wrapper' and v is None) or first(lambda k, v: k == 'r:game-result-winner' and v is None)
        b['rebet_label'] = first(lambda k, v: k == 'deal' and v == 'REBET')
        hin = [(round(t), op(v)) for t, k, v in ev if k == HUD and v and t > 2000]
        b['hud_in_start'] = hin[0][0] if hin else None
        b['bets_open'] = next((t for t, o in hin if o >= 1.0), None)
        rl = [round(t) for t, k, v in ev if k == 'r:roads-layout' and v and t > 2000]
        b['roads_in_start'] = rl[0] if rl else None
        b['onboarding_bubble'] = first(lambda k, v: k == 'r:popup-bubble' and v)
        # camera
        ct = [(round(t), v) for t, k, v in ev if k == 'camTarget']
        def cam(pred):
            return next((t for t, v in ct if pred(v)), None)
        b['cam_dealing_start'] = cam(lambda v: v.endswith('>tableDealing'))
        b['cam_dealing_end'] = cam(lambda v: v == 'tableDealing')
        # the phone controller switches straight to tableWin (no 'a>b' flight flag): the move starts
        # when the named target changes and ends at the last camera-pose change before the return
        b['cam_win_start'] = cam(lambda v: v.endswith('>tableWin') or v == 'tableWin')
        b['cam_return_start'] = next((t for t, v in ct if v.endswith('>tableFocus') and b['cam_dealing_start'] is not None and t > b['cam_dealing_start']), None)
        b['cam_return_end'] = next((t for t, v in ct if v == 'tableFocus' and b['cam_return_start'] is not None and t > b['cam_return_start']), None)
        b['cam_targets'] = [v for t, v in ct]
        b['cam_win_end'] = None
        if b['cam_win_start'] is not None and b['cam_return_start'] is not None:
            cams = [round(t) for t, k, v in ev if k == 'cam' and b['cam_win_start'] <= t < b['cam_return_start']]
            b['cam_win_end'] = cams[-1] if cams else None
        # meshes
        tracks = defaultdict(list)
        for t, k, v in ev:
            if k.startswith('m:'): tracks[k[2:]].append((t, parse_pos(v)))
        lightning, table, tmult, smult = [], [], [], []
        for name, tr in tracks.items():
            m = re.match(r'card-([0-9TJQKA]+[SHDC])-back-(\w+)', name)
            pts = [(t, p) for t, p in tr if p]
            if m and pts:
                z_last = pts[-1][1][2]
                zs = [p[2] for t, p in pts if p != (0.0, 0.0, 0.0)]
                if not zs: continue
                gone = next((t for t, p in tr if p is None), None)
                rec_c = {'card': m.group(1), 'id': m.group(2)[:8], 'first': round(pts[0][0]), 'gone': round(gone) if gone is not None else None}
                ys_all = [p[1] for t, p in pts if p != (0.0, 0.0, 0.0)]
                if max(zs) > 0.5 or max(ys_all) > 1.0:
                    # a Lightning card: rises into its holder (desktop, z > 0.5) or flies down into a
                    # row above the table (phone, y > 1.0); settled when it stops moving
                    rec_c['_track'] = [(t, p) for t, p in pts if p != (0.0, 0.0, 0.0)]
                    lightning.append(rec_c)
                else:
                    xs = [(t, p) for t, p in pts if p != (0.0, 0.0, 0.0) and p[2] < 0.35]
                    if not xs: continue
                    # landing: first sample after which x stays within 0.01 of the resting x for the hand
                    rest = None
                    for j, (t, p) in enumerate(xs):
                        if abs(p[0]) > 0.05 and all(abs(q[0] - p[0]) < 0.01 for tt, q in xs[j:j + 3]) and p[0] < 0.45:
                            rest = (t, p); break
                    if rest is None: continue
                    rec_c['landed'] = round(rest[0]); rec_c['x'] = rest[1][0]
                    rec_c['side'] = 'player' if rest[1][0] < 0 else 'banker'
                    after = [(t, p) for t, p in xs if t > rest[0]]
                    lift = next((t for t, p in after if p[1] >= 0.685 and abs(p[0] - rest[1][0]) < 0.06), None)
                    rec_c['reveal_lift'] = round(lift) if lift is not None else None
                    if lift is not None:
                        down = next((t for t, p in after if t > lift and p[1] <= 0.665 and abs(p[0] - rest[1][0]) < 0.06), None)
                        rec_c['reveal_down'] = round(down) if down is not None else None
                    gather = next((t for t, p in after if abs(p[0] - rest[1][0]) > 0.08 or p[2] < 0.12), None)
                    rec_c['gather'] = round(gather) if gather is not None else None
                    table.append(rec_c)
            mm = re.match(r'multiplier-(\d+)x', name)
            if mm and pts:
                z = [p[2] for t, p in pts if p != (0.0, 0.0, 0.0)]
                if not z: continue
                e = {'x': int(mm.group(1)), 'first': round(pts[0][0]), 'pos': pts[-1][1]}
                if z[-1] > 0.5 or pts[-1][1][1] > 1.0: pass  # the Lightning card's own label
                elif z[-1] > 0.15: tmult.append(e)
                else: smult.append(e)
        lightning.sort(key=lambda c: c['first'])
        # settled: the first sample within 0.01 of where the card rests once dealing is under way
        # (500 ms after the first table card appears); the holders idle-float slightly afterwards
        deal0 = min((c['first'] for c in table), default=None)
        for c in lightning:
            tr_ = c.pop('_track')
            ref = [p for t, p in tr_ if deal0 is not None and t <= deal0 + 500]
            rest = ref[-1] if ref else tr_[-1][1]
            c['settled'] = round(next(t for t, p in tr_ if max(abs(a - b) for a, b in zip(p, rest)) < 0.01))
        # a card's landing and reveal belong to the deal, which ends at the result banner; later
        # movement (the gather) is not a landing or a reveal
        res = b['result_banner']
        if res is not None:
            table = [c for c in table if c['landed'] < res]
            for c in table:
                if c.get('reveal_lift') is not None and c['reveal_lift'] > res: c['reveal_lift'] = None
        table.sort(key=lambda c: c['landed'])
        # tombstone multipliers: same x as the lightning card
        tomb = defaultdict(list)
        for name, tr in tracks.items():
            mm = re.match(r'multiplier-(\d+)x', name)
            pts = [(t, p) for t, p in tr if p]
            if mm and pts and (pts[-1][1][2] > 0.5 or pts[-1][1][1] > 1.0): tomb[round(pts[-1][1][0], 2)].append(int(mm.group(1)))
        for c in lightning:
            tr = [p for t, p in tracks[[n for n in tracks if c['id'] in n and 'back' in n][0]] if p]
            xk = round(tr[-1][0], 2) if tr else None
            c['multiplier'] = tomb.get(xk, [None])[0]
        b['lightning'] = lightning; b['table'] = table
        b['n_lightning'] = len(lightning)
        b['lightning_first'] = lightning[0]['first'] if lightning else None
        b['lightning_last_settled'] = max((c['settled'] for c in lightning), default=None)
        b['table_multipliers'] = sorted([(m['first'], m['x']) for m in tmult])
        b['spot_multipliers'] = sorted([(m['first'], m['x'], [round(v, 2) for v in m['pos']]) for m in smult])
        b['strike'] = next((round(t) for t, k, v in ev if k.startswith('m:lightning-lines') and v), None)
        b['deal_first_card'] = table[0]['first'] if table else None
        b['deal_4th_landed'] = table[3]['landed'] if len(table) >= 4 else None
        revs = sorted(c['reveal_lift'] for c in table if c.get('reveal_lift') is not None)
        b['reveals'] = revs
        b['n_table_cards'] = len(table)
        # deal order is Player, Banker, Player, Banker, then any third cards (Player before Banker)
        for name, j in (('p1', 0), ('b1', 1), ('p2', 2), ('b2', 3)):
            if len(table) > j:
                b['land_' + name] = table[j]['landed']; b['reveal_' + name] = table[j].get('reveal_lift')
        for c in table[4:]:
            b['land_third_' + c['side']] = c['landed']; b['reveal_third_' + c['side']] = c.get('reveal_lift')
        b['deal_order_sides'] = [c['side'] for c in table]
        b['third_cards'] = [(c['side'], c['landed']) for c in table[4:]]
        g = [c['gather'] for c in table if c.get('gather') is not None]
        b['gather_start'] = min(g) if g else None
        b['table_gone'] = max((c['gone'] for c in table if c.get('gone') is not None), default=None)
        b['lightning_gone'] = max((c['gone'] for c in lightning if c.get('gone') is not None), default=None)
        b['winning_chips'] = first(lambda k, v: k.startswith('m:') and 'winning-top-chip' in k and v)
        b['losing_chips_gone'] = first(lambda k, v: k.startswith('m:') and 'bet-top-chip' in k and v is None)
        # hands and matches from the dealt cards
        hands = {'player': [c['card'] for c in table if c['side'] == 'player'], 'banker': [c['card'] for c in table if c['side'] == 'banker']}
        b['hands'] = hands
        b['totals'] = {s: sum(card_value(c) for c in h) % 10 for s, h in hands.items()}
        lid = {c['card']: c.get('multiplier') for c in lightning}
        b['matches'] = {s: [(c, lid[c]) for c in h if c in lid] for s, h in hands.items()}
        out.append(b)
    return out

if __name__ == '__main__':
    d = json.load(open(sys.argv[1].rstrip('/') + '/session.json'))
    for r in analyse(d):
        r['session'] = sys.argv[1].rstrip('/').split('/')[-1]
        print(json.dumps(r))

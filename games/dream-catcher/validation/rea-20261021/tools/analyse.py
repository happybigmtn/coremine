#!/usr/bin/env python3
"""analyse.py SESSION_DIR [SESSION_DIR...] -- per-round beats for the Dream Catcher REA campaign.

Anchor: commit = the SPIN input's epoch time. DOM beats come from the read-only observer log (page clock,
rAF resolution); camera moves from energy.json (screencast compositor clock); everything in ms from commit.
Writes SESSION_DIR/rounds.json. Beats (None when absent):
  spin_accepted     SPIN label leaves SPIN (QUICK SPIN at Normal/Relax) or the button hides (Fast)
  grid_out_start/end   the DOM betting grid starts/stops moving after commit (board drops toward the wheel view)
  stop              the history row changes: the wheel's final stop (SpinReady), for every spin of a chain
  settle            TOTAL BET becomes LAST WIN (win) or $0 (no win) after the last stop
  spin_button_hidden  the spin button's last visible frame after the last stop
  rebet             the button's label becomes REBET (bets open again)
  win_on / win_off  the YOU WIN message's first visible frame / first frame without it (the observer logs
                    changes only); win_off None and win_off_incomplete true when its disappearance was not witnessed
  grid_back_start/end  the grid's return movement before the next round
  cam_moves         [start, end] of every camera move (background-strip motion energy > 1.5, gaps < 450 ms merged: the screencast drops frames under load)
  multipliers       the history entries 2X / 7X that landed in this round, in order
"""
import sys, json, os

def segs(energy, t0, t1, thr=1.5, gap=450, minlen=250):
    out = []; cur = None
    for t, e in energy:
        if t < t0 or t > t1: continue
        if e > thr:
            if cur and t - cur[1] <= gap: cur[1] = t
            else:
                if cur: out.append(cur)
                cur = [t, t]
    if cur: out.append(cur)
    return [s for s in out if s[1] - s[0] >= minlen]

def analyse(d):
    S = json.load(open(os.path.join(d, 'session.json')))
    E = json.load(open(os.path.join(d, 'energy.json'))) if os.path.exists(os.path.join(d, 'energy.json')) else []
    log = sorted(S['obsLog'], key=lambda x: x[0])
    # a round right after an errored round starts from an unknown state: excluded (kept in session.json)
    errs = {r['round'] for r in S['rounds'] if r.get('error')}
    rounds = [r for r in S['rounds'] if 'spin' in r and not r.get('error') and (r['round'] - 1) not in errs]
    out = []
    for i, r in enumerate(rounds):
        c = r['spin']
        nxt = rounds[i + 1].get('rebet', rounds[i + 1]['spin']) if i + 1 < len(rounds) else c + 90000
        # the next round's first input (rebet or chip) bounds this round
        firsts = [x['t'] for x in S['inputs'] if c + 500 < x['t'] < nxt + 1 and x['label'] in ('rebet', 'chip-0.10', 'spin')]
        end = min(firsts) - 1 if firsts else nxt
        L = [x for x in log if c - 20 <= x[0] <= end]
        rel = lambda t: None if t is None else round(t - c, 1)
        b = {'session': os.path.basename(d.rstrip('/')), 'round': r['round'], 'speed': S['speed'], 'device': S['device'], 'want': r['want'], 'rebet_input': 'rebet' in r, 'win_text': r.get('win'), 'recent': r.get('recent')}
        st = None
        acc = None; stops = []; prev_recent = None; settle = None; rebet = None; won = []; hidden = None; grid = []
        last = {}
        for t, k, v in [x for x in log if x[0] < c]: last[k] = v
        prev_recent = next((v for t, k, v in reversed([x for x in log if x[0] < c]) if k == 'recent' and v and not v.startswith(' ')), None)
        for t, k, v in L:
            if k == 'spin' and acc is None and v not in ('SPIN', 'REBET'): acc = t
            if k == 'hot':
                if acc is None and 'spin-button=' not in (v or ''): acc = t
                # the observer logs changes only: the message lasts until the first record without it
                if 'winning-message' in (v or ''):
                    if not won: won.append(t)
                elif won and len(won) == 1: won.append(t)
                if stops and 'spin-button=' not in (v or '') and hidden is None: hidden = t
            if k == 'recent' and v and not v.startswith(' ') and v != prev_recent: stops.append((t, v)); prev_recent = v  # phone: the row gains an empty first item at SPIN, filled at the stop
            if k == 'totalTitle' and (v or '').upper() == 'LAST WIN' and settle is None and t > c + 300: settle = t
            if k == 'total' and v and v.replace(' ', '') == '$0' and settle is None and t > c + 300: settle = t
            if k == 'spin' and v == 'REBET' and rebet is None and t > c + 300: rebet = t
            if k == 'grid': grid.append(t)
        stop = stops[-1][0] if stops else None
        hidden = next((t for t, k, v in L if stop is not None and t >= stop and k == 'hot' and 'spin-button=' not in (v or '')), None)
        def run(ts, t0, t1):
            ts = [t for t in ts if t0 <= t <= t1]
            if not ts: return None, None
            start = ts[0]; e = start
            for t in ts[1:]:
                if t - e > 400: break
                e = t
            return start, e
        go_s, go_e = run(grid, c, (stops[0][0] if stops else end))
        gb_s, gb_e = run(grid, (stop or c) + 100, end)
        b.update({
            'spin_accepted': rel(acc), 'grid_out_start': rel(go_s), 'grid_out_end': rel(go_e),
            'stops': [rel(t) for t, _ in stops], 'stop': rel(stop), 'settle': rel(settle),
            'spin_button_hidden': rel(hidden), 'rebet': rel(rebet),
            'win_on': rel(won[0]) if won else None, 'win_off': rel(won[1]) if len(won) > 1 else None,
            'win_off_incomplete': len(won) == 1,
            'grid_back_start': rel(gb_s), 'grid_back_end': rel(gb_e),
            'cam_moves': [[rel(a), rel(z)] for a, z in segs(E, c - 200, end)] if E else None,
            'cam_moves_tight': [[rel(a), rel(z)] for a, z in segs(E, c - 200, end, gap=200)] if E else None,
        })
        # multiplier phase: the auto-spin countdown ring (spin-disabled-timer) after the first stop, then the re-spin
        if len(stops) > 1:
            t1 = stops[0][0]; timer = None; respin = None
            for t, k, v in L:
                if t <= t1: continue
                if timer is None and k == 'hot' and 'spin-disabled-timer' in (v or ''): timer = t
                elif timer is not None and respin is None and ((k == 'spin' and v == 'QUICK SPIN') or (k == 'hot' and 'spin-button=' not in (v or ''))): respin = t
            b['mult_timer_on'] = rel(timer); b['mult_respin'] = rel(respin)
        # outcomes of this round: the new history entries, newest first
        hist = [v for _, v in stops]
        b['outcomes'] = [h.split()[0] for h in hist]
        b['multipliers'] = [o for o in b['outcomes'] if o.upper().endswith('X')]
        b['branch'] = ('multiplier-' + '-'.join(b['multipliers'])) if b['multipliers'] else ('win' if b['win_on'] is not None else 'no-win')
        out.append(b)
    return out

if __name__ == '__main__':
    for d in sys.argv[1:]:
        res = analyse(d)
        json.dump(res, open(os.path.join(d, 'rounds.json'), 'w'), indent=0)
        for b in res: print(b['session'], b['round'], b['branch'], b['outcomes'], 'acc', b['spin_accepted'], 'stop', b['stop'], 'settle', b['settle'], 'win', b['win_on'], b['win_off'], 'rebet', b['rebet'], 'cam', b['cam_moves'])

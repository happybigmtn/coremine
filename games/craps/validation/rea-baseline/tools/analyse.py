#!/usr/bin/env python3
"""analyse.py SESSION_DIR [--no-video] [--no-audio] -> JSON lines, one per roll.

DOM beats from the read-only observer log (ms from the ROLL press, 'commit'), camera moves and dice
motion from the screencast (median and max of a grid of patch energies: a camera move changes every
patch, dice change a few), audio onsets from the null-sink recording (spectral flux)."""
import json, sys, os


def segments(tt, ee, thr_frac=0.05, min_peak=1.5, merge_gap=250, min_len=150):
    """Camera moves in a per-frame energy series (times tt, median patch energy ee).

    Each move is {'start', 'end', 'peak', 'complete'}. A move still above threshold at the last sample is
    cut off by the observation boundary (end of the window or of the screencast): its end is only the
    last frame seen, so it is marked incomplete and must not establish an end time or a duration."""
    if len(tt) < 3: return []
    pk = max(ee)
    if pk < min_peak: return []
    on = [e > max(thr_frac * pk, 0.25) for e in ee]
    segs = []; s = None
    for j, v in enumerate(on):
        if v and s is None: s = j
        if (not v) and s is not None:
            segs.append({'start': tt[s], 'end': tt[j - 1], 'peak': float(max(ee[s:j])), 'complete': True}); s = None
    if s is not None: segs.append({'start': tt[s], 'end': tt[-1], 'peak': float(max(ee[s:])), 'complete': False})
    # merge gaps under merge_gap ms (irregular screencast delivery)
    m = []
    for a in segs:
        if m and a['start'] - m[-1]['end'] < merge_gap:
            m[-1] = {'start': m[-1]['start'], 'end': a['end'], 'peak': max(m[-1]['peak'], a['peak']), 'complete': a['complete']}
        else: m.append(dict(a))
    # a short complete blip is noise; an incomplete one is kept so the boundary stays visible
    return [x for x in m if x['end'] - x['start'] > min_len or not x['complete']]


def main(argv):
    import numpy as np
    d = argv[1]
    S = json.load(open(os.path.join(d, 'session.json')))
    log = S['obsLog']; dev = S['device']
    VIDEO = '--no-video' not in argv and os.path.exists(os.path.join(d, 'screencast.mkv'))
    AUDIO = '--no-audio' not in argv and os.path.exists(os.path.join(d, 'audio.mka'))

    def series(key):
        return [(t, v) for t, k, v in log if k == key]
    def op(v):
        return None if v is None else float(v.split('@')[0])
    def first(key, t0, t1, pred):
        for t, v in series(key):
            if t0 <= t <= t1 and pred(v):
                return t
        return None
    def last_val(key, t):
        v = None
        for tt, vv in series(key):
            if tt <= t: v = vv
            else: break
        return v
    def money(s):
        try: return float(s.replace('$', '').replace(',', ''))
        except Exception: return None

    rounds = [r for r in S['rounds'] if not r.get('error') and r.get('commit')]
    out = []
    for i, r in enumerate(rounds):
        c = r['commit']; nxt = rounds[i + 1]['commit'] if i + 1 < len(rounds) else c + 40000
        rec = {'session': os.path.basename(d.rstrip('/')), 'device': dev, 'round': r['round'], 'total': r.get('total'),
               'win': bool(r.get('win') and 'YOU WIN' in r['win']), 'book': r.get('book'),
               'pointBefore': r.get('pointBefore'), 'pointAfter': r.get('pointAfter')}
        pb, pa, tot = r.get('pointBefore'), r.get('pointAfter'), r.get('total')
        if pb is None: rec['kind'] = 'come-out-point' if pa not in (None,) else ('come-out-natural' if tot in (7, 11) else 'come-out-craps')
        elif pb == 'unknown': rec['kind'] = 'unknown'
        else: rec['kind'] = 'point-made' if tot == pb else ('seven-out' if tot == 7 else 'point-neutral')
        B = {}
        FK = 'op:chip-stack' if dev in ('portrait', 'landscape') else 'op:spin-button'  # phones keep ROLL visible; the chip rail fades
        B['press'] = first('spinState', c, c + 2000, lambda v: True)
        B['footer_out_start'] = first(FK, c, c + 3000, lambda v: v is not None and op(v) < 0.95)
        B['footer_out_end'] = first(FK, c, c + 4000, lambda v: v is not None and op(v) < 0.05)
        res = first('recent', c, nxt, lambda v: v != r.get('recentBefore'))
        if res is None: continue
        B['result'] = res
        B['message_in'] = first('op:winning-message-wrapper', res - 200, res + 3000, lambda v: v is not None and op(v) > 0.05)
        B['total_in_end'] = first('op:winning-total', res - 200, res + 3000, lambda v: v is not None and op(v) >= 0.95)
        B['win_amount_in_end'] = first('op:win-amount', res - 200, res + 3000, lambda v: v is not None and op(v) >= 0.95)
        bal0 = money(last_val('balance', res - 50))
        B['credit'] = first('balance', res - 500, res + 3000, lambda v: money(v) != bal0)
        B['last_win_label'] = first('totalTitle', res - 500, res + 3000, lambda v: v == 'LAST WIN')
        B['footer_in_label'] = first('spinLabel', res, nxt, lambda v: v == 'ROLL') if dev not in ('portrait', 'landscape') else None
        B['footer_in_start'] = first(FK, res, nxt, lambda v: v is not None and op(v) > 0.05)
        B['bets_open'] = first(FK, res, nxt, lambda v: v is not None and op(v) >= 0.95)
        tie = B['total_in_end'] or res
        B['message_out_start'] = first('op:winning-total', tie + 50, nxt, lambda v: v is not None and op(v) < 0.95)
        B['message_out_end'] = first('win', res + 50, nxt, lambda v: v is None)
        B['promo_bubble'] = first('roles', res, nxt, lambda v: 'popup-bubble' in v)
        rec['abs'] = {k: v for k, v in B.items() if v is not None}
        rec['ms'] = {k: round(v - c) for k, v in B.items() if v is not None}
        rec['ms_from_result'] = {k: round(v - res) for k, v in B.items() if v is not None}
        out.append(rec)

    # video: per-frame patch-energy statistics
    if VIDEO and out:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import media
        fr = json.load(open(os.path.join(d, 'frames.json')))
        ts = np.array([f['ts'] for f in fr]); W0, H0 = fr[0]['w'], fr[0]['h']
        vw, vh = media.video_info(os.path.join(d, 'screencast.mkv'))
        sx, sy = vw / W0, vh / H0
        # canvas area in CSS px, excluding top HUD strip and the footer
        if dev in ('desktop', 'small'):
            box = (0, 110, W0, H0 - 160) if dev == 'desktop' else (0, 110, W0, H0 - 140)
        else:
            box = (0, 70, W0, H0 - 260)
        x0, y0, x1, y1 = [int(round(v)) for v in (box[0] * sx, box[1] * sy, box[2] * sx, box[3] * sy)]
        GW, GH = 12, 8
        prev = None; med = []; mx = []
        for k, f in enumerate(media.frames(os.path.join(d, 'screencast.mkv'), crop=(x0, y0, x1 - x0, y1 - y0), scale=(240, 160))):
            f = f.astype(np.float32)
            if prev is None: med.append(0); mx.append(0); prev = f; continue
            dd = np.abs(f - prev)
            p = dd.reshape(GH, 160 // GH, GW, 240 // GW).mean(axis=(1, 3))
            if p.max() < 0.05 and med:  # the screencast re-sent an identical frame: carry the last value
                med.append(med[-1]); mx.append(mx[-1]); continue
            prev = f
            med.append(float(np.median(p))); mx.append(float(p.max()))
        n = min(len(med), len(ts)); med = np.array(med[:n]); mx = np.array(mx[:n]); ts = ts[:n]
        def moves(t0, t1):
            sel = (ts >= t0) & (ts <= t1)
            return segments([float(x) for x in ts[sel]], [float(x) for x in med[sel]])
        for rec in out:
            c = [r for r in rounds if r['round'] == rec['round']][0]['commit']; A = rec['abs']
            res = A['result']; bo = A.get('bets_open', res + 6000)
            a = moves(c, res)
            if a:
                big = max(a, key=lambda x: x['peak'])
                rec['ms']['cam_out_start'] = round(a[0]['start'] - c); rec['ms']['cam_out_peak'] = round(big['peak'], 2)
                if big['complete']:
                    rec['ms']['cam_out_end'] = round(big['end'] - c)
                    # dice: max-patch energy while the camera is still (after the move) until the result
                    sel = (ts > big['end']) & (ts < res + 1500)
                    if sel.sum() > 3:
                        tt = ts[sel]; e = mx[sel] - med[sel]
                        act = tt[e > 6]
                        if len(act):
                            rec['ms']['dice_motion_first'] = round(act[0] - c)
                else: rec['cam_out_incomplete'] = True
            b = moves(res, bo + 2500)
            if b:
                big = max(b, key=lambda x: x['peak'])
                rec['ms_from_result']['cam_back_start'] = round(big['start'] - res); rec['ms']['cam_back_start'] = round(big['start'] - c)
                if big['complete']:
                    rec['ms_from_result']['cam_back_end'] = round(big['end'] - res); rec['ms']['cam_back_end'] = round(big['end'] - c)
                else: rec['cam_back_incomplete'] = True  # cut off by the window or the end of the screencast
            rec['video_end_ms'] = round(float(ts[-1]) - c)
            rec['video_fps'] = round(float(1000 / np.median(np.diff(ts[(ts > c) & (ts < res)]))) if ((ts > c) & (ts < res)).sum() > 2 else 0, 1)

    if AUDIO and out:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import media
        pcm, at, rate = media.audio(os.path.join(d, 'audio.mka'), rate=16000)
        hop = 160; win = 512
        nfr = (len(pcm) - win) // hop
        if nfr > 10:
            idx = np.arange(win)[None, :] + hop * np.arange(nfr)[:, None]
            spec = np.abs(np.fft.rfft(pcm[idx] * np.hanning(win), axis=1))
            flux = np.maximum(0, np.diff(np.log1p(spec * 50), axis=0)).sum(axis=1)
            rms = np.sqrt((pcm[idx] ** 2).mean(axis=1))
            ft = np.array([at(i * hop + win / 2) for i in range(1, nfr)]) * 1000
            thr = np.median(flux) + 6 * np.median(np.abs(flux - np.median(flux))) + 5
            peaks = [j for j in range(1, len(flux) - 1) if flux[j] > thr and flux[j] >= flux[j - 1] and flux[j] >= flux[j + 1]]
            on = []
            for j in peaks:
                if on and ft[j] - on[-1][0] < 40: continue
                on.append((ft[j], float(flux[j]), float(rms[j + 1])))
            for rec in out:
                c = [r for r in rounds if r['round'] == rec['round']][0]['commit']; A = rec['abs']
                hi = A.get('bets_open', A['result'] + 6000) + 2500
                rec['audio_onsets'] = [[round(t - c), round(f, 1), round(20 * np.log10(max(a, 1e-6)), 1)] for t, f, a in on if c - 300 <= t <= hi]
    for rec in out:
        rec.pop('abs', None)
        print(json.dumps(rec))


if __name__ == '__main__':
    main(sys.argv)

"""Dragon Tiger REA audio cues (read-only analysis of a session's null-sink capture).

The capture (audio.mka, FLAC, wall-clock pts from ffmpeg's pulse input with -copyts) is decoded to
48 kHz mono. Each cue template is the reference's own source for that buffer (private evidence in
research/evidence/games-dragon-tiger-rea/sounds/, used only to recognise cues, never shipped).
Matching uses log energy in 40 log-spaced bands (80 Hz-16 kHz, 1024-sample window, 5 ms hop), so
the reference's per-play detune (up to +/-75 cents) barely moves a template's band pattern.
Normalised cross-correlation over the first <=250 ms of each template; a cue is a local maximum
with NCC >= its threshold and frame energy above half the session's median frame energy (a silence gate); two voice detections within 400 ms keep the
higher score; detections of different effects may overlap and are all kept. Onset time = the matched frame's start (epoch ms).
Usage: python audio.py SESSION_DIR -> SESSION_DIR/audio-cues.json
"""
import json, sys, subprocess, numpy as np
SR, NFFT, HOP = 48000, 1024, 240
import os
SND = os.path.join(os.path.dirname(os.path.abspath(__file__)), *(['..'] * 5), 'research', 'evidence', 'games-dragon-tiger-rea', 'sounds')
CUES = {  # cue -> (template wav, threshold)
    'tap(dealNow)': ('tap', .88), 'slideCardFromShoe': ('cards_slideCardFromShoe', .80), 'cardFlip': ('cards_cardFlip', .78),
    'cardsInHolder': ('cards_cardsInHolder', .80), 'moveDeckShort': ('cards_moveDeckShort', .75), 'placeChip': ('placeChip', .80),
    'selectChip': ('selectChip', .80), 'repeatDouble': ('repeatDouble', .80), 'undo': ('undo', .80), 'clickingFail': ('clickingFail', .80),
    'clickUIButton': ('clickUIButton', .80), 'chipstack': ('chipstack', .80), 'openPopup': ('openPopup', .80),
    'riffle': ('cards_riffle', .75), 'deckDropOnCloth': ('cards_deckDropOnCloth', .80), 'deckDropOnDeck': ('cards_deckDropOnDeck', .78),
    'cutCardInDeck': ('cards_cutCardInDeck', .80), 'cutCardOutOfDeck': ('cards_cutCardOutOfDeck', .80), 'deckInShoe': ('cards_deckInShoe', .80),
    'deckOutOfShoe': ('cards_deckOutOfShoe', .80), 'moveDeck': ('cards_moveDeck', .75), 'shoeSlider': ('cards_shoeSlider', .78),
    'voice_dragonWins': ('voice_dragonWins.en_f', .72), 'voice_tigerWins': ('voice_tigerWins.en_f', .72), 'voice_tie': ('voice_tie.en_f', .72),
    'voice_suitedTie': ('voice_suitedTie.en_f', .72), 'voice_placeBets': ('voice_placeBets.en_f', .72),
}

CONTAINERS = {'moveDeckShort', 'moveDeck', 'riffle', 'deckDropOnDeck'}  # container sources hold several variants back to back
def variants(x, gap=.03):
    env = np.convolve(np.abs(x), np.ones(240) / 240, 'same'); on = env > env.max() * .01
    segs, i = [], 0
    while i < len(x):
        if on[i]:
            j = i
            while j < len(x) and (on[j] or (j + int(gap * SR) < len(x) and on[j:j + int(gap * SR)].any())): j += 1
            if j - i > .05 * SR: segs.append(x[i:j])
            i = j
        else: i += 1
    return segs or [x]

def load(path):
    a = subprocess.run(['ffmpeg', '-v', 'error', '-i', path, '-ac', '1', '-ar', str(SR), '-f', 'f32le', '-'], capture_output=True).stdout
    return np.frombuffer(a, np.float32)

_edges = np.geomspace(80, 16000, 41); _freqs = np.fft.rfftfreq(NFFT, 1 / SR)
_bands = [(np.searchsorted(_freqs, _edges[i]), max(np.searchsorted(_freqs, _edges[i + 1]), np.searchsorted(_freqs, _edges[i]) + 1)) for i in range(40)]
def bands(x):
    n = 1 + max(0, (len(x) - NFFT) // HOP)
    idx = np.arange(NFFT)[None, :] + HOP * np.arange(n)[:, None]
    fr = x[idx] * np.hanning(NFFT)[None, :]
    S = np.abs(np.fft.rfft(fr, axis=1)) ** 2
    B = np.stack([S[:, a:b].sum(1) for a, b in _bands], 1)
    return np.log10(B + 1e-9), S.sum(1)

def ncc(X, T):
    m = len(T); n = len(X) - m + 1
    if n <= 0: return np.zeros(0)
    t = (T - T.mean()); t /= np.linalg.norm(t) + 1e-12
    W = np.lib.stride_tricks.sliding_window_view(X, (m, X.shape[1]))[:, 0].reshape(n, -1)
    W = W - W.mean(1, keepdims=True)
    return (W @ t.ravel()) / (np.linalg.norm(W, axis=1) + 1e-12)

def detect(d):
    start = float(json.loads(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'stream=start_time', '-of', 'json', f'{d}/audio.mka'], capture_output=True, text=True).stdout)['streams'][0]['start_time'])
    x = load(f'{d}/audio.mka'); X, E = bands(x)
    floor = 0.5 * np.median(E) + 1e-9  # gate only silence; works with music muted and under music
    dets = []
    for cue, (wav, th) in CUES.items():
        full = load(f'{SND}/{wav}.wav')
        for t in variants(full) if cue in CONTAINERS else [full]:
            t = t[:int(.25 * SR)] if len(t) > .25 * SR else t
            T, Et = bands(np.concatenate([t, np.zeros(NFFT)]))
            keep = Et > Et.max() * 1e-3; T = T[: max(4, int(np.nonzero(keep)[0].max()) + 1)] if keep.any() else T
            c = ncc(X, T)
            for i in np.nonzero(c >= th)[0]:
                lo, hi = max(0, i - len(T) // 2), i + len(T) // 2 + 1
                if c[i] == c[lo:hi].max() and E[i:i + 4].max() > floor:
                    dets.append((start * 1000 + i * HOP / SR * 1000, cue, float(c[i])))
    dets.sort()
    out = []
    for t, cue, s in dets:  # suppression: other cues within 60 ms, any two voice cues within 400 ms, same cue within 80 ms
        # suppression: two voice cues within 400 ms keep the better; a cue's own repeats within 80 ms merge.
        # Different effects may overlap (a flip and the short tap template can both match one transient), so
        # they are all kept and the round analysis picks cues by name and window.
        prev = next((k for k in range(len(out) - 1, -1, -1) if t - out[k][0] < 400 and ((cue.startswith('voice') and out[k][1].startswith('voice')) or (out[k][1] == cue and t - out[k][0] < 80))), None)
        if prev is not None:
            if s > out[prev][2]: out[prev] = (t, cue, s)
            continue
        out.append((t, cue, s))
    return {'start_epoch_s': start, 'duration_s': len(x) / SR, 'cues': [[round(t, 1), c, round(s, 3)] for t, c, s in out]}

if __name__ == '__main__':
    d = sys.argv[1]; r = detect(d)
    json.dump(r, open(f'{d}/audio-cues.json', 'w'))
    print(d, 'cues', len(r['cues']))

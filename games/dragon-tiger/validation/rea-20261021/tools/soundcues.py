"""Dragon Tiger sound cue table from the reference's shipped sound configuration (ecasOptions.json,
evo-dragontiger-rng) and the game bundle's sound player (which game moment fires which event).
Writes ../sound-cues.json. Durations are the atlas sample counts at 48 kHz; nothing of the sounds ships.
Usage: python soundcues.py BUNDLE_DIR"""
import json, sys, os
B = sys.argv[1]
d = json.load(open(os.path.join(B, 'ecasOptions.json')))
ev = {e['id']: e['actions'] for e in d['eventConfig']}
buf = d['soundConfig']['buffers']; cont = d['soundConfig']['containers']
atlas = {}
for grp in ('base', 'common', 'evo-baccarat-rng'):
    for name, f, n, _ in d['atlas'][grp]: atlas[name] = n
for name, f, n, tag in d['atlas']['evo-localization']:
    if tag == 'en_f': atlas.setdefault(name + '.en_f', n)
# game moment -> event, from the bundle's sound player (rngdragont.regular.55b12ce5.js, class with play*Sound methods)
MOMENTS = {
    'dealNow': 'DEAL pressed (played synchronously in the DEAL handler)', 'slideCardFromShoe': 'each card leaves the shoe (deal, burn)',
    'cardFlip': 'each card is turned face up (bet hands; not in free hands, which deal face up)', 'cardsInHolder': 'cards dropped into the discard holder',
    'moveDeckShort': 'cards collected from the felt after a hand ("playCollectCardsSound")', 'dragonWins': 'result voice, Dragon', 'tigerWins': 'result voice, Tiger',
    'tieWins': 'result voice, Tie', 'suitedTieWins': 'result voice, Suited Tie', 'betsOpen': 'first betting phase after load (voice, once: playIntroSound)',
    'placeChip': 'chip placed', 'selectChip': 'chip selected', 'chipstack': 'chips stacked/settled after a hand', 'undo': 'undo', 'repeat': 'repeat (REBET)', 'double': 'double (x2)',
    'repeatDouble': 'repeat/double button', 'clickingFail': 'refused click', 'clickUIButton': 'UI button click (+1, broom, menus)', 'openPopup': 'popup opened',
    'riffle': 'shuffle: riffle', 'deckDropOnCloth': 'shuffle: deck dropped on felt', 'deckDropOnDeck': 'shuffle: deck on deck', 'cutCardOutOfDeck': 'shuffle: cut card out',
    'cutCardInDeck': 'cut: cut card inserted', 'deckOutOfShoe': 'shuffle: deck out of shoe', 'deckInShoe': 'shuffle: deck into shoe', 'moveDeck': 'shuffle: deck moved',
    'shoeSlider': 'shoe slider (args SliderOut/SliderInEmptyShoe/SliderInDeck)', 'timerTick': 'timer tick (initialDelay 0.45 s; not observed in this game)',
    'ecas-ready': 'music start: DragonTigerMusic loop, fadeIn 2.5 s, gain 0.3',
}
rows = []
for e, moment in MOMENTS.items():
    acts = ev.get(e)
    if not acts: rows.append({'event': e, 'moment': moment, 'action': None}); continue
    for a in acts:
        arg = (a.get('args') or [{}])[0]; name = arg.get('name')
        b = buf.get(name) or cont.get(name) or {}
        src = b.get('sourceName') if isinstance(b, dict) else None
        n = atlas.get(src) or atlas.get((src or '') + '.en_f')
        rows.append({'event': e, 'moment': moment, 'action': a['type'], 'buffer': name, 'bus': b.get('destinationName'), 'gain': arg.get('gain', b.get('gain')),
                     'detune_cents': arg.get('detune', b.get('detune')), 'highpass_hz': arg.get('highpass'), 'loop': arg.get('loop'), 'fade_in_s': arg.get('fadeIn'),
                     'initial_delay_s': arg.get('initialDelay'), 'container_voices': len(b.get('voices', [])) if 'voices' in b else None,
                     'source_duration_ms': round(n / 48000 * 1000, 1) if n else None})
out = {'schema_version': 1, 'source': 'ecasOptions.json (evo-dragontiger-rng, sha256 in the evidence index) and rngdragont.regular.55b12ce5.js',
       'buses': {x['id']: x.get('destination') for x in d['soundConfig']['buses']}, 'stealers': d['soundConfig']['stealers'],
       'voice': 'English female set loaded by the demo (en_f); voice buffers play on the voice bus at gain 0.631 (-4 dB) with detune -40..+30 cents; one voice at a time (fadeOut 0.1 s)',
       'cues': rows}
json.dump(out, open(os.path.join(os.path.dirname(__file__), '..', 'sound-cues.json'), 'w'), indent=1)
print(len(rows), 'cues')

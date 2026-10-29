"""soundcues.py ECAS_OPTIONS_JSON DISTRIBUTIONS_JSON > sound-cues.json -- the reference's sound-event map (event ->
action, buffer, bus, gain, detune, stealer; no audio data) beside each observed cue's timing (desktop, music muted)."""
import json, sys
d = json.load(open(sys.argv[1])); dist = json.load(open(sys.argv[2]))
oc = d['originalConfig']; buf = oc['buffers']; cont = oc['containers']
events = {}
for k, acts in oc['events'].items():
    if k.startswith(('common_volume', 'BetStake', 'language_')): continue
    out = []
    for a in acts:
        e = {x: a[x] for x in a if x in ('action', 'name', 'gain', 'detune', 'initialDelay', 'fadeOut', 'offset', 'duration', 'highpass', 'event')}
        n = a.get('name')
        if n in buf: e['bus'] = buf[n]['destinationName']; e['buffer'] = {x: buf[n][x] for x in buf[n] if x not in ('sourceName', 'destinationName')}
        if n in cont: e['bus'] = cont[n]['destinationName']; e['container'] = {'strategy': cont[n]['strategy'], 'voices': len(cont[n]['voices'])}
        out.append(e)
    events[k] = out
obs = {}
for beat, br in dist.get('desktop', {}).items():
    if beat.endswith('_sound') or beat.startswith(('golden_reveal_sound', 'card_slide', 'flip_sound', 'result_sound', 'golden_sound')):
        obs[beat] = br
json.dump({'source': 'ecasOptions.json (game evo-baccarat-goldenwealth-rng, version ' + d['meta']['version'] + ', hash ' + d['meta']['hash']['short'] + ')',
           'buses': {k: v.get('gain', 1) for k, v in oc['buses'].items()}, 'stealers': oc['stealers'], 'events': events,
           'observed_desktop_music_muted_ms': obs,
           'observed_mapping': {
               'deal_tap_sound': 'dealNow -> tap (commit + 44 ms)',
               'hud_cue_sound': 'unidentified buffer; waveform identical to bets_open_sound (correlation 1.00)',
               'golden_reveal_sound_start': 'openBowl/multipliersAppear bed (goldenOpenPot, cardsFly), 2.6 s',
               'card_slide_1_sound': 'slideCardFromShoe, one per card, every ~530 ms during the deal flight',
               'card_flip_1_sound': 'cardFlip; the face shows ~290 ms later with a soft settle',
               'result_sound': 'voice_playerWins / voice_bankerWins / voice_tie (voiced, ~1 s); boosted rounds: particlesFly + winCounterLoop bed from ~1.9 s before the ribbon',
               'credit_sound': 'at the credit; buffer not identified (coinsFly or chipstack candidates)',
               'bets_open_sound': 'same buffer as hud_cue_sound'}}, sys.stdout, indent=1)

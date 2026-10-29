"""LJ-16 (Codex e38a85e9 B2): the winning composites are open-ended in every profile, because the
chip payout flight was not recovered; and cadence-bands.json is what bands_from_bundle.py writes.
Usage: python3 -I tests/test_bands.py   (exit 0 when every check holds; standard library only)
"""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS = os.path.dirname(HERE)
BANDS = os.path.join(TOOLS, '..', '..', 'cadence-bands.json')
WIN = ('last_dealer_card_to_bets_open_win', 'last_dealer_card_to_bets_open_win_strike')
fail = []
committed = json.load(open(BANDS))
for name, profile in committed['profiles'].items():
    for row in WIN:
        r = profile['phases'][row]
        if r['max_ms'] is not None:
            fail.append(f'{name}/{row}: max_ms {r["max_ms"]} caps an open-ended row')
        if r['median_ms'] is not None:
            fail.append(f'{name}/{row}: median_ms {r["median_ms"]} on an open-ended row')
        if 'payout flight' not in r.get('median_basis', ''):
            fail.append(f'{name}/{row}: no median_basis naming the unrecovered payout flight')
        if not isinstance(r['min_ms'], (int, float)):
            fail.append(f'{name}/{row}: no known lower bound')
with tempfile.TemporaryDirectory() as tmp:
    out = os.path.join(tmp, 'cadence-bands.json')
    subprocess.run([sys.executable, '-I', os.path.join(TOOLS, 'bands_from_bundle.py'),
                    os.path.join(TOOLS, '..', 'bundle-constants.json'), out], check=True, capture_output=True)
    if json.load(open(out)) != committed:
        fail.append('cadence-bands.json is not what bands_from_bundle.py writes')
for f in fail:
    print('FAIL', f)
print('bands check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)

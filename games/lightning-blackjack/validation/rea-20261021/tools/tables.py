"""Print the cadence bands as Markdown tables (for the research note). Usage: tables.py cadence-bands.json DEVICE [BEAT_PREFIX...]"""
import json, sys
C = json.load(open(sys.argv[1])); dev = sys.argv[2]; pre = sys.argv[3:]
P = C['profiles']['normal'][dev]
print(f"| Beat | Branch | Anchor | n | min | median | p90 | max | Band (ms) | Configured |")
print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
for b in P['beats']:
    if pre and not any(b['beat'].startswith(p) for p in pre):
        continue
    o = b['observed']
    print(f"| `{b['beat']}` | {b['branch']} | {b['anchor']} | {o['n']} | {o['min']} | {o['median']} | {o['p90']} | {o['max']} | {b['band_ms'][0]}–{b['band_ms'][1]} | {b['configured'] or ''} |")

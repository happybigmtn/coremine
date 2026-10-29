# python3 grepctx.py PATTERN [N] [BEFORE] [AFTER] -- regex context search over the captured, private bundles
# (research aid; reads only the gitignored evidence copies, prints target text as data)
import re, sys, glob, os
D = os.environ.get('BUNDLES', os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../../../../research/evidence/games-lightning-blackjack-rea/20261021/bundle-app'))
pat = sys.argv[1]; n = int(sys.argv[2]) if len(sys.argv) > 2 else 3
a = int(sys.argv[3]) if len(sys.argv) > 3 else 200; b = int(sys.argv[4]) if len(sys.argv) > 4 else 400
for f in sorted(glob.glob(D + '/*.js')):
    s = open(f, encoding='utf-8', errors='replace').read()
    idx = [m.start() for m in re.finditer(pat, s)]
    if not idx: continue
    print(f'## {os.path.basename(f)} {pat} {len(idx)}')
    for i in idx[:n]:
        print(f'  @{i}:', s[max(0, i - a):i + b].replace('\n', ' ')); print()

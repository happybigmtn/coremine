"""mod.py BUNDLE ID... -- print webpack modules (method shorthand `ID(R,D,G){...}`) by brace matching."""
import re, sys
s = open(sys.argv[1]).read()
def module(mid):
    m = re.search(r'[,{]' + mid + r'\((?:[A-Za-z_$]+,?){1,3}\)\{', s)
    if not m: return None
    i = m.end() - 1; d = 0; j = i; q = None
    while j < len(s):
        c = s[j]
        if q:
            if c == '\\': j += 2; continue
            if c == q: q = None
        elif c in '"\'`': q = c
        elif c == '{': d += 1
        elif c == '}':
            d -= 1
            if d == 0: return m.start() + 1, s[m.start() + 1:j + 1]
        j += 1
for mid in sys.argv[2:]:
    r = module(mid)
    print(f'=== module {mid} @', r and r[0], 'len', r and len(r[1])); print(r[1] if r else None)

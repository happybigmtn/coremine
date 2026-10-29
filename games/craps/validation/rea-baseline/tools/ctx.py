#!/usr/bin/env python3
"""ctx.py FILE KEY [BEFORE] [AFTER] [MAX] -- print each occurrence of KEY in FILE with surrounding text (read-only)."""
import sys
f, k = sys.argv[1], sys.argv[2]
b = int(sys.argv[3]) if len(sys.argv) > 3 else 200
a = int(sys.argv[4]) if len(sys.argv) > 4 else 400
m = int(sys.argv[5]) if len(sys.argv) > 5 else 5
s = open(f, encoding='utf-8', errors='replace').read()
i = 0; n = 0
while n < m:
    i = s.find(k, i)
    if i < 0: break
    print(f'--- @{i}'); print(s[max(0, i-b):i+a]); i += len(k); n += 1

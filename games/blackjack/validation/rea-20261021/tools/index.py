#!/usr/bin/env python3
"""index.py EVIDENCE_ROOT OUT.json -- sanitized index of the private captures: every file's path, bytes and SHA-256,
except files named *.private.* (demo entry URL, captured help text), which are counted but not hashed or named.
Screencast frames are summarised per session (count, bytes, SHA-256 of the sorted per-frame hash list)."""
import hashlib, json, os, sys
root, outp = sys.argv[1], sys.argv[2]
files = []; private = 0; frames = {}
for dp, dn, fn in os.walk(root):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f); rel = os.path.relpath(p, root)
        if '.private.' in f: private += 1; continue
        h = hashlib.sha256(open(p, 'rb').read()).hexdigest(); b = os.path.getsize(p)
        if os.sep + 'frames' + os.sep in os.sep + rel and f.endswith('.jpg'):
            k = rel.split(os.sep + 'frames' + os.sep)[0]
            fr = frames.setdefault(k, {'count': 0, 'bytes': 0, 'hashes': []}); fr['count'] += 1; fr['bytes'] += b; fr['hashes'].append(h)
            continue
        files.append({'path': rel, 'bytes': b, 'sha256': h})
fsum = {k: {'count': v['count'], 'bytes': v['bytes'], 'sha256_of_hash_list': hashlib.sha256('\n'.join(v['hashes']).encode()).hexdigest()} for k, v in frames.items()}
json.dump({'root': 'research/evidence/games-blackjack-rea (gitignored)', 'files': files, 'frames': fsum, 'private_files_not_indexed': private}, open(outp, 'w'), indent=1)
print(len(files), 'files;', sum(v['count'] for v in fsum.values()), 'frames;', private, 'private')

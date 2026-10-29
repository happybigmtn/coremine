#!/usr/bin/env python3
"""sanitize_config.py RAW_CONFIG.json OUT.json -- the committed extract of the served game configuration.

Keeps flags, limits and presentation keys; removes the capture client's address and every player, casino,
session or user identifier. The raw configuration stays in the private evidence only. Standard library only."""
import json, re, sys

# exact keys, then any key naming an identifier or a credential
DROP = {'remoteIp', 'ip', 'clientIp'}
DROP_RE = re.compile(r'(session|player|casino|user|account|token|auth|jsession|cookie|nick)', re.I)
IPV4 = re.compile(r'\d{1,3}(\.\d{1,3}){3}')


def sanitize(cfg):
    return {k: v for k, v in cfg.items()
            if k not in DROP and not DROP_RE.search(k) and not (isinstance(v, str) and IPV4.fullmatch(v))}


def main(argv):
    with open(argv[1]) as f: cfg = json.load(f)
    with open(argv[2], 'w') as f: json.dump(sanitize(cfg), f, indent=1); f.write('\n')


if __name__ == '__main__':
    main(sys.argv)

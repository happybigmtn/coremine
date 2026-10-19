#!/usr/bin/env python3
"""Hash the EVM artifacts each named configuration builds from one checkout, to compare two checkouts.

    python -B scripts/coremine_configured_artifacts.py --root <checkout> --out <scratch directory> > hashes.json

For PRRP's Foundry profiles (default, hyperevm-rehearsal, elysium) it hashes the creation and runtime code of
PrrpMine and PrrpToken; for each named configuration file (configurations/prrp-local.json, copper-local.json) it
hashes CoreMine's and CoreToken's code and the unsigned creation data of `python -m coremine.build`. Each build
is made twice: with the compiler's metadata trailer (which hashes source paths and comments) and without it
(`cbor_metadata = false`, `bytecode_hash = "none"`), which is the executable code alone. Run it on two
checkouts and compare the JSON: equal "no-metadata" entries mean the same executable code.

It builds into `--out` only; it signs nothing, starts no chain and changes nothing in the checkout.
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

PROFILES = ('default', 'hyperevm-rehearsal', 'elysium')
CONFIGURATIONS = ('prrp-local', 'copper-local')


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def compiled(directory, contract):
    """The one artifact of `contract` with code, wherever Foundry placed it."""
    found = [p for p in directory.rglob(f'{contract}.json') if p.parent.name.endswith('.sol')
             and json.loads(p.read_text()).get('bytecode', {}).get('object', '0x') != '0x']
    if len(found) != 1:
        raise SystemExit(f'expected one compiled {contract} under {directory}, found {found}')
    return json.loads(found[0].read_text())


def hashes(root, out):
    result = {}
    for metadata in (True, False):
        env = dict(os.environ)
        if not metadata:
            env |= {'FOUNDRY_CBOR_METADATA': 'false', 'FOUNDRY_BYTECODE_HASH': 'none'}
        kind = 'with-metadata' if metadata else 'no-metadata'
        for profile in PROFILES:
            built = out / kind / profile
            subprocess.run(['forge', 'build', '--root', str(root / 'contracts/perp'), '--offline', '--force',
                            '--out', str(built / 'out'), '--cache-path', str(built / 'cache')],
                           env=env | {'FOUNDRY_PROFILE': profile}, check=True, capture_output=True)
            for contract in ('PrrpMine', 'PrrpToken'):
                artifact = compiled(built / 'out', contract)
                result[f'{kind}/forge-{profile}/{contract}/creation'] = sha(artifact['bytecode']['object'])
                result[f'{kind}/forge-{profile}/{contract}/runtime'] = sha(artifact['deployedBytecode']['object'])
        for name in CONFIGURATIONS:
            built = out / kind / name
            subprocess.run([sys.executable, '-B', '-m', 'coremine.build', f'configurations/{name}.json',
                            '--out', str(built)], cwd=root, env=env, check=True, capture_output=True)
            for contract in ('CoreMine', 'CoreToken'):
                artifact = json.loads((built / 'out' / f'{contract}.sol' / f'{contract}.json').read_text())
                result[f'{kind}/build-{name}/{contract}/creation'] = sha(artifact['bytecode']['object'])
                result[f'{kind}/build-{name}/{contract}/runtime'] = sha(artifact['deployedBytecode']['object'])
            unsigned = json.loads((built / 'unsigned-deployment.json').read_text())
            result[f'{kind}/build-{name}/unsigned-creation-data'] = sha(unsigned['unsigned_creation']['data'])
            result[f'{kind}/build-{name}/abi'] = sha(json.dumps(unsigned['abi'], sort_keys=True))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--root', type=Path, required=True, help='the checkout to build')
    parser.add_argument('--out', type=Path, required=True, help='a scratch directory for the builds')
    args = parser.parse_args()
    print(json.dumps(hashes(args.root.resolve(), args.out.resolve()), indent=1, sort_keys=True))


if __name__ == '__main__':
    main()

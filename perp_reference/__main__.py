"""Command line of the PERP mining reference model. One JSON object per run.

    python -B -m perp_reference check                  compare the published vector file with a fresh build
    python -B -m perp_reference write                  rebuild the published vector file
    python -B -m perp_reference write --out FILE       build the vectors somewhere else

The model publishes several vector files. With no choice the commands above act on the first, the mining
constructions (format perp-mining-vectors-v1). `--vectors` selects another: `tip`, the commitment with tip terms,
the padded tree, the reward split, the default tip and the break-even count (format prrp-tip-vectors-v1);
`emission`, eras, budgets, the mined ceiling, rewards and the airdrop tree (format prrp-emission-vectors-v1);
`settlement`, the exchange's settlement arithmetic (format prrp-settlement-vectors-v1). `mining-99801` and
`tip-99801` are the first two built for a mine on chain number 99801, the Elysium test network, and published
under `docs/specs/perp-mining-vectors/chain-99801/` (`chain_vectors.py`).

    python -B -m perp_reference check --vectors tip
    python -B -m perp_reference write --vectors emission [--out FILE]

`--vectors all` acts on every file at once: one command regenerates them all.

    python -B -m perp_reference write --vectors all                rewrite every published file in its place
    python -B -m perp_reference write --vectors all --out DIR      write each under DIR at its path in the repository
    python -B -m perp_reference check --vectors all                compare every published file with a fresh build

Run from the repository root. `check` exits 1 when the bytes differ.
"""
import argparse
import hashlib
import json
import pathlib
import sys

from . import chain_vectors, emission_vectors, settlement_vectors, tip_vectors, vectors

FILES = {'mining': vectors, 'tip': tip_vectors, 'emission': emission_vectors, 'settlement': settlement_vectors,
         'mining-99801': chain_vectors.MINING, 'tip-99801': chain_vectors.TIP}
ROOT = pathlib.Path(__file__).resolve().parent.parent


def one(command: str, chosen, built: bytes, file: pathlib.Path) -> dict:
    report = {'format': chosen.FORMAT, 'bytes': len(built), 'sha256': hashlib.sha256(built).hexdigest(),
              'file': str(file)}
    if command == 'write':
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(built)
    else:
        report['matches'] = file.read_bytes() == built
    return report


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog='python -m perp_reference', description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    check = commands.add_parser('check', help='compare a vector file with a fresh build, byte for byte')
    check.add_argument('--file', type=pathlib.Path)
    write = commands.add_parser('write', help='build the vectors and write them')
    write.add_argument('--out', type=pathlib.Path, help='a file; with --vectors all, a directory')
    for command in (check, write):
        command.add_argument('--vectors', choices=sorted(FILES) + ['all'], default='mining',
                             help='which vector file (default: mining), or all of them')
    args = parser.parse_args(argv)

    if args.vectors == 'all':
        if args.command == 'check' and args.file:
            parser.error('--file names one file; it cannot be used with --vectors all')
        files = []
        for chosen in FILES.values():
            file = chosen.VECTOR_FILE
            if args.command == 'write' and args.out:
                file = args.out / file.relative_to(ROOT)
            files.append(one(args.command, chosen, chosen.render(), file))
        report = {'command': args.command, 'vectors': 'all', 'files': files}
        if args.command == 'check':
            report['matches'] = all(entry['matches'] for entry in files)
        print(json.dumps(report))
        return 0 if report.get('matches', True) else 1

    chosen = FILES[args.vectors]
    file = (args.out if args.command == 'write' else args.file) or chosen.VECTOR_FILE
    report = {'command': args.command, **one(args.command, chosen, chosen.render(), file)}
    print(json.dumps(report))
    return 0 if report.get('matches', True) else 1


if __name__ == '__main__':
    sys.exit(main())

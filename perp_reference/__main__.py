"""Command line of the PERP mining reference model. One JSON object per run.

    python -B -m perp_reference check                  compare the published vector file with a fresh build
    python -B -m perp_reference write                  rebuild the published vector file
    python -B -m perp_reference write --out FILE       build the vectors somewhere else

The model publishes two vector files. With no choice the commands above act on the first, the mining
constructions (format perp-mining-vectors-v1). `--vectors emission` selects the second: eras, budgets, the mined
ceiling, rewards and the airdrop tree (format prrp-emission-vectors-v1).

    python -B -m perp_reference check --vectors emission
    python -B -m perp_reference write --vectors emission [--out FILE]

Run from the repository root. `check` exits 1 when the bytes differ.
"""
import argparse
import hashlib
import json
import pathlib
import sys

from . import emission_vectors, vectors

FILES = {'mining': vectors, 'emission': emission_vectors}


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog='python -m perp_reference', description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    check = commands.add_parser('check', help='compare a vector file with a fresh build, byte for byte')
    check.add_argument('--file', type=pathlib.Path)
    write = commands.add_parser('write', help='build the vectors and write them')
    write.add_argument('--out', type=pathlib.Path)
    for command in (check, write):
        command.add_argument('--vectors', choices=sorted(FILES), default='mining',
                             help='which of the two vector files (default: mining)')
    args = parser.parse_args(argv)

    chosen = FILES[args.vectors]
    built = chosen.render()
    report = {'command': args.command, 'format': chosen.FORMAT, 'bytes': len(built),
              'sha256': hashlib.sha256(built).hexdigest()}
    if args.command == 'write':
        out = args.out or chosen.VECTOR_FILE
        out.write_bytes(built)
        report['file'] = str(out)
        print(json.dumps(report))
        return 0
    file = args.file or chosen.VECTOR_FILE
    report['file'] = str(file)
    report['matches'] = file.read_bytes() == built
    print(json.dumps(report))
    return 0 if report['matches'] else 1


if __name__ == '__main__':
    sys.exit(main())

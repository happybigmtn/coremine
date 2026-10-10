"""Command line of the PERP mining reference model. One JSON object per run.

    python -B -m perp_reference check                  compare the published vector file with a fresh build
    python -B -m perp_reference write                  rebuild the published vector file
    python -B -m perp_reference write --out FILE       build the vectors somewhere else

Run from the repository root. `check` exits 1 when the bytes differ.
"""
import argparse
import hashlib
import json
import pathlib
import sys

from . import vectors


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog='python -m perp_reference', description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    check = commands.add_parser('check', help='compare a vector file with a fresh build, byte for byte')
    check.add_argument('--file', type=pathlib.Path, default=vectors.VECTOR_FILE)
    write = commands.add_parser('write', help='build the vectors and write them')
    write.add_argument('--out', type=pathlib.Path, default=vectors.VECTOR_FILE)
    args = parser.parse_args(argv)

    built = vectors.render()
    report = {'command': args.command, 'format': vectors.FORMAT, 'bytes': len(built),
              'sha256': hashlib.sha256(built).hexdigest()}
    if args.command == 'write':
        args.out.write_bytes(built)
        report['file'] = str(args.out)
        print(json.dumps(report))
        return 0
    report['file'] = str(args.file)
    report['matches'] = args.file.read_bytes() == built
    print(json.dumps(report))
    return 0 if report['matches'] else 1


if __name__ == '__main__':
    sys.exit(main())

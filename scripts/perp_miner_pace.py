#!/usr/bin/env python3
"""Stand in front of the computing program and give its `run` the timing of a slower machine.

    python -B scripts/perp_miner_pace.py <perp-miner> <pace file> run <the arguments of perp-miner run>

The local-chain script of ticket 47 uses this to pace a miner: short epochs need a computation that takes a
stated share of the work window, whatever the machine. The real program is run with the same arguments and
every line it prints is passed on unchanged, but its `result` line, and what follows it, only once the
stated number of seconds have passed since this program was started; the `result` line then gives those
seconds as its `compute_seconds`, the computing time a slower machine would report and the miner measures its
speed by. The pace file is read at that moment, so the script can change the pace of a later epoch during a
run:

    {"seconds": 24, "epochs": {"3": 34}}

Each withheld `result` line is also appended to `<pace file>.log` with the clock at which the real program
printed it, which is how the script knows that a computation is finished while the miner does not have its
commitment yet. Nothing here computes anything, reads a chain or loads a key.
"""
import json
import subprocess
import sys
import time


def main(real, pace_file, *arguments):
    began = time.time()
    epoch = arguments[arguments.index('--epoch') + 1]
    process = subprocess.Popen([real, *arguments], stdout=subprocess.PIPE, text=True)
    for line in process.stdout:
        step = json.loads(line)
        if step.get('step') == 'result':
            with open(pace_file + '.log', 'a') as log:
                log.write(json.dumps(dict(epoch=int(epoch), printed_at=time.time(), line=line)) + '\n')
            with open(pace_file) as file:
                pace = json.load(file)
            time.sleep(max(0.0, began + pace['epochs'].get(epoch, pace['seconds']) - time.time()))
            step['compute_seconds'] = max(step['compute_seconds'], time.time() - began)
            line = json.dumps(step, separators=(',', ':')) + '\n'
        sys.stdout.write(line)
        sys.stdout.flush()
    return process.wait()


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:]))

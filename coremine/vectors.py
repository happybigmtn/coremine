"""Publish deterministic mining vectors for one independent deployment configuration."""
import argparse
import hashlib
import json
from pathlib import Path
from coremine.configuration import load
from perp_reference import mining


def render(config_path):
    config = load(config_path)
    mine = mining.Mine(config['chain_id'], bytes(range(0xa1, 0xb5)), int(config['modulus'], 16),
                       config['squarings'], config['primality_rounds'], config['epoch_budget'])
    seed = bytes(range(32))
    recipient = bytes(range(0x11, 0x25))
    proof = mining.prove(mine, 1, seed, recipient)
    fingerprint = mining.work_fingerprint(mine, 1, recipient, proof.result)
    commitment = mining.commitment(fingerprint, 0, bytes(20))
    number = lambda value: '0x' + mining.value(value).hex()
    return {'format':'coremine-independent-evm-vector/1',
        'configuration':config['deployment_identity'],
        'configuration_sha256':hashlib.sha256(Path(config_path).read_bytes()).hexdigest(),
        'chain_id':config['chain_id'], 'mine':'0x'+mine.address.hex(), 'epoch':1,
        'seed':'0x'+seed.hex(), 'recipient':'0x'+recipient.hex(),
        'modulus':config['modulus'], 'squarings':config['squarings'], 'rounds':config['primality_rounds'],
        'base':number(proof.base), 'result':number(proof.result), 'proof':number(proof.proof),
        'prime':'0x'+proof.prime.to_bytes(32,'big').hex(), 'hint':proof.hint,
        'commitment':'0x'+commitment.hex(), 'tip':'0', 'payee':'0x'+'00'*20,
        'test_modulus_warning':'Published factors permit shortcuts; this is not a production modulus.'}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('configuration',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args()
    args.out.parent.mkdir(parents=True,exist_ok=True)
    args.out.write_text(json.dumps(render(args.configuration),indent=2)+'\n')


if __name__=='__main__':main()

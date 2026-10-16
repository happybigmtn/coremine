"""Build one fixed EVM currency and write unsigned deployment artifacts."""
import argparse
import hashlib
import json
from pathlib import Path
from coremine.configuration import constructor_arguments, load
from coremine.local_demo import build


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('configuration', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    config = load(args.configuration)
    output = args.out.resolve()
    creation = build(args.configuration, output)
    artifact = json.loads((output / 'out/CoreMine.sol/CoreMine.json').read_text())
    runtime_bytes = len(artifact['deployedBytecode']['object'].removeprefix('0x')) // 2
    deployment = creation + constructor_arguments(config).hex()
    init_bytes = len(deployment.removeprefix('0x')) // 2
    if runtime_bytes > 24576 or init_bytes > 49152:
        raise ValueError('Configured deployment exceeds standard EVM code-size limits')
    result = {'format': 'coremine-unsigned-evm-deployment/1', 'mode': config['mode'],
        'deployment_identity': config['deployment_identity'], 'chain_id': config['chain_id'],
        'name': config['name'], 'symbol': config['symbol'], 'decimals': config['decimals'],
        'independent_supply': True, 'public_deployment_authorized': False,
        'test_modulus_factors_public': bool(config.get('modulus_factors_public')),
        'configuration_sha256': hashlib.sha256(args.configuration.read_bytes()).hexdigest(),
        'runtime_bytes': runtime_bytes, 'init_code_and_arguments_bytes': init_bytes,
        'unsigned_creation': {'chainId': hex(config['chain_id']), 'data': deployment, 'value': '0x0'},
        'abi': artifact['abi']}
    (output / 'unsigned-deployment.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'out': str(output), 'chain_id': config['chain_id'], 'runtime_bytes': runtime_bytes,
                      'init_code_and_arguments_bytes': init_bytes}))


if __name__ == '__main__':
    main()

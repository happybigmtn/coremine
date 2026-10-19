"""Validate named independent EVM deployments and generate their build layer."""
import argparse
import json
import re
from pathlib import Path
from eth_abi import encode
from eth_utils import keccak
from perp_reference.schedule import lifetime_mined

ROOT = Path(__file__).resolve().parents[1]
NATIVE_MAX = (1 << 63) - 1


def exact_uint(value, field):
    """Accept a JSON integer or its canonical unsigned decimal spelling."""
    if type(value) is int:
        result = value
    elif type(value) is str and len(value) <= 78 and re.fullmatch(r"0|[1-9][0-9]*", value):
        result = int(value)
    else:
        raise ValueError(f'{field} must be an integer or canonical unsigned decimal string')
    if not 0 <= result < 1 << 256:
        raise ValueError(f'{field} must fit uint256')
    return result


def load(path):
    return validate_configuration(json.loads(Path(path).read_text()))


def validate_configuration(configuration):
    """Validate a supplied mapping with the same domain used by file loading."""
    if type(configuration) is not dict:
        raise ValueError('Configuration must be a JSON object')
    config = dict(configuration)
    if config['mode'] != 'independent-native':
        raise ValueError('This configuration creates a separate native currency, not shared global supply.')
    for field in ('chain_id', 'epoch_budget', 'work_window', 'proof_window', 'era_length',
                  'squarings', 'primality_rounds', 'earliest_start', 'airdrop_ceiling', 'decimals'):
        config[field] = exact_uint(config[field], field)
    if not config['name'] or not config['symbol']:
        raise ValueError('Token name and symbol must be nonempty')
    if config['decimals'] != 18:
        raise ValueError('The EVM token uses 18 minor-unit decimals')
    if min(config['chain_id'], config['work_window'], config['proof_window'],
           config['era_length'], config['squarings']) <= 0:
        raise ValueError('Chain, windows, era length and work must be positive')
    for field in ('chain_id', 'squarings', 'work_window', 'proof_window', 'earliest_start'):
        if config[field] > NATIVE_MAX:
            raise ValueError(f'{field} exceeds the native miner signed64 domain')
    if not 0 < config['epoch_budget'] < 1 << 88:
        raise ValueError('epoch_budget must be positive and below2^88')
    if config['earliest_start'] + config['work_window'] + config['proof_window'] > NATIVE_MAX:
        raise ValueError('earliest_start/work_window/proof_window exceed the native deadline domain')
    if config['primality_rounds'] != 64:
        raise ValueError('Named deployments require the existing 64-round primality workload')
    if config['epoch_budget'] > ((1 << 256) - 1) // 2 // config['era_length']:
        raise ValueError('Mining schedule exceeds the original arithmetic bound')
    if lifetime_mined(config['epoch_budget'], config['era_length']) + config['airdrop_ceiling'] >= 1 << 256:
        raise ValueError('Combined lifetime mint ceilings exceed uint256')
    modulus = bytes.fromhex(config['modulus'].removeprefix('0x'))
    if len(modulus) != 256 or not modulus[0] & 128 or not modulus[-1] & 1:
        raise ValueError('The modulus must be an odd 2048-bit integer')
    root = bytes.fromhex(config['airdrop_root'].removeprefix('0x'))
    if len(root) != 32:
        raise ValueError('Airdrop root must be 32 bytes')
    # Store the exact validated bytes in the one representation consumed by
    # fingerprints, constructor encoding and native command-line arguments.
    config['modulus'] = '0x' + modulus.hex()
    config['airdrop_root'] = '0x' + root.hex()
    return config


def fingerprints(config):
    c = config
    mine = keccak(encode(['bytes32'] + ['uint256'] * 9 + ['bytes32'],
        [keccak(bytes.fromhex(c['modulus'][2:])), c['squarings'], c['work_window'], c['proof_window'],
         c['epoch_budget'], c['era_length'], c['primality_rounds'], 16, 24, c['earliest_start'],
         bytes.fromhex(c['airdrop_root'][2:])]))
    token = keccak(encode(['uint256'] * 4 + ['bytes32'], [c['epoch_budget'], c['work_window'],
        c['era_length'], c['earliest_start'], bytes.fromhex(c['airdrop_root'][2:])]))
    wrap = lambda value: keccak(encode(['bytes32', 'string', 'string', 'uint256'],
        [value, c['name'], c['symbol'], c['airdrop_ceiling']])).hex()
    return {'mine': '0x' + wrap(mine), 'token': '0x' + wrap(token)}



def validate_startup_data(manifest, observations):
    """Check supplied facts only; never observe a chain, signer or filesystem."""
    pending = ['live_rpc_and_deployment_admission', 'signer_possession_and_consent',
               'live_funds_fees_and_refundable_deposits', 'private_filesystem',
               'work_window_feasibility_and_worker_lifecycle']
    result = {'version': 1, 'family': 'evm', 'ready_to_mine': False,
              'runtime_admission': 'pending', 'pending_checks': pending}
    code = 'invalid_manifest'
    try:
        def record(value, keys):
            if type(value) is not dict or set(value) != set(keys.split()):
                raise ValueError('shape')
            return value
        def word(value, size):
            if type(value) is not str or not re.fullmatch('0x[0-9a-f]{' + str(size * 2) + '}', value):
                raise ValueError('word')
            return value
        def account(value):
            value = word(value, 20)
            if int(value, 16) == 0:
                raise ValueError('zero account')
            return value
        record(manifest, 'version configuration genesis mine token mine_code_sha256 token_code_sha256 payer signer recipient maximum_transaction_fee maximum_lifecycle_fee')
        if type(manifest['version']) is not int or manifest['version'] != 1:
            raise ValueError('version')
        supplied_config = record(manifest['configuration'], 'mode decimals modulus squarings work_window proof_window primality_rounds earliest_start airdrop_root local_demonstration_only modulus_factors_public name symbol chain_id epoch_budget era_length airdrop_ceiling deployment_identity')
        if any(type(supplied_config[key]) is not str or not supplied_config[key] for key in ('name', 'symbol', 'deployment_identity', 'modulus', 'airdrop_root')):
            raise ValueError('configuration text')
        if any(type(supplied_config[key]) is not bool for key in ('local_demonstration_only', 'modulus_factors_public')):
            raise ValueError('configuration flags')
        config = validate_configuration(supplied_config)
        for key in ('mine', 'token', 'payer', 'signer', 'recipient'):
            account(manifest[key])
        for key in ('genesis', 'mine_code_sha256', 'token_code_sha256'):
            word(manifest[key], 32)
        if manifest['mine'] == manifest['token'] or manifest['payer'] != manifest['signer']:
            raise ValueError('identity')
        tx_cap = exact_uint(manifest['maximum_transaction_fee'], 'maximum_transaction_fee')
        total_cap = exact_uint(manifest['maximum_lifecycle_fee'], 'maximum_lifecycle_fee')
        if not 0 < tx_cap <= total_cap:
            raise ValueError('caps')
        code = 'invalid_observations'
        record(observations, 'chain_id genesis mine token mine_code_sha256 token_code_sha256 mine_fingerprint token_fingerprint payer signer recipient financials directory')
        if exact_uint(observations['chain_id'], 'chain_id') != config['chain_id']:
            raise ValueError('chain')
        for key in ('genesis', 'mine', 'token', 'mine_code_sha256', 'token_code_sha256', 'payer', 'signer', 'recipient'):
            if type(observations[key]) is not str or observations[key] != manifest[key]:
                raise ValueError('binding')
        hashes = fingerprints(config)
        if any(observations[key + '_fingerprint'] != hashes[key] for key in ('mine', 'token')):
            raise ValueError('configuration')
        code = 'invalid_financials'
        financials = record(observations['financials'], 'balance refundable_deposits reserve transaction_fee lifecycle_fee')
        amounts = {key: exact_uint(value, key) for key, value in financials.items()}
        needed = amounts['refundable_deposits'] + amounts['reserve'] + amounts['lifecycle_fee']
        if needed >= 1 << 256:
            raise ValueError('overflow')
        if not 0 < amounts['transaction_fee'] <= amounts['lifecycle_fee']:
            raise ValueError('fee estimate')
        code = 'fee_cap_exceeded'
        if amounts['transaction_fee'] > tx_cap or amounts['lifecycle_fee'] > total_cap:
            raise ValueError('cap')
        code = 'insufficient_supplied_balance'
        if amounts['balance'] < needed:
            raise ValueError('balance')
        code = 'unsafe_supplied_directory'
        directory = record(observations['directory'], 'exists is_directory absolute owner_matches symlink mode')
        if any(type(directory[key]) is not bool for key in ('exists', 'is_directory', 'absolute', 'owner_matches', 'symlink')):
            raise ValueError('metadata')
        if not all(directory[key] for key in ('exists', 'is_directory', 'absolute', 'owner_matches')) or directory['symlink']:
            raise ValueError('directory')
        if exact_uint(directory['mode'], 'mode') != 0o700:
            raise ValueError('permissions')
    except (ValueError, TypeError, KeyError, OverflowError):
        return result | {'supplied_data': 'refused', 'refusals': [code]}
    return result | {'supplied_data': 'consistent', 'refusals': []}


def generate(path, output):
    config = load(path)
    hashes = fingerprints(config)
    output = Path(output).resolve()
    output.mkdir(parents=True, exist_ok=True)
    # Retain the established EVM block/hash and per-item controls; change only the
    # explicitly configured chain identity and exact constructor approval hashes.
    layer = (ROOT / 'contracts/perp/src/chains/hyperevm/PrrpChainLayer.sol').read_text()
    layer = layer.replace('"../common/PrrpChainRules.sol"', '"core-chain-rules/PrrpChainRules.sol"')
    layer = layer.replace('"prrp-release/PrrpApprovedRelease.sol"', '"./ApprovedConfiguration.sol"')
    layer = layer.replace('PrrpApprovedRelease', 'ApprovedConfiguration')
    layer = layer.replace('if (chainNumber == LOCAL_CHAIN) return ChainKind.Local;', '')
    layer = layer.replace('if (chainNumber == HYPEREVM_TESTNET)', f'if (chainNumber == {config["chain_id"]})')
    layer = layer.replace('contractName == "PrrpMine"', 'contractName == "CoreMine"')
    layer = layer.replace('contractName == "PrrpToken"', 'contractName == "CoreToken"')
    (output / 'PrrpChainLayer.sol').write_text(layer)
    (output / 'ApprovedConfiguration.sol').write_text('// SPDX-License-Identifier: MIT\npragma solidity ^0.8.30;\n'
        f'library ApprovedConfiguration {{ bytes32 internal constant MINE = {hashes["mine"]}; '
        f'bytes32 internal constant TOKEN = {hashes["token"]}; }}\n')
    (output / 'configuration.json').write_text(json.dumps(config | {'fingerprints': hashes}, indent=2) + '\n')
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('config', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    print(generate(args.config, args.out))


def constructor_arguments(config):
    c = config
    return encode(['bytes'] + ['uint256'] * 7 + ['bytes32', '(string,string,uint256)'],
        [bytes.fromhex(c['modulus'][2:]), c['squarings'], c['work_window'], c['proof_window'],
         c['epoch_budget'], c['era_length'], c['primality_rounds'], c['earliest_start'],
         bytes.fromhex(c['airdrop_root'][2:]), (c['name'], c['symbol'], c['airdrop_ceiling'])])


if __name__ == '__main__':
    main()

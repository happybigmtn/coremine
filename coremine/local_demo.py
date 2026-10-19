"""Mine, interrupt/resume, commit, prove and collect on a new isolated Anvil."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
from eth_abi import encode
from coremine.configuration import ROOT, generate, load, constructor_arguments
from scripts.perp_miner_local_chain import LocalChain, PROOF_TYPE, ZERO_ADDRESS, address_of, build_miner, selector


def build(config_path, output):
    generated = generate(config_path, output / 'chain')
    remappings = [
        '@openzeppelin/contracts/=' + str(ROOT / 'tutorial/contracts/lib/openzeppelin-contracts/contracts') + '/',
        'prrp-chain/=' + str(generated) + '/',
        'prrp-release/=' + str(ROOT / 'contracts/perp/src/chains/hyperevm/releases/testnet') + '/',
        'prrp-chain-facts/=' + str(ROOT / 'contracts/perp/test/chains/facts/hyperevm') + '/',
        'core-chain-rules/=' + str(ROOT / 'contracts/perp/src/chains/common') + '/',
    ]
    subprocess.run(['forge', 'build', '--root', str(ROOT / 'contracts/perp'), '--offline',
        '--out', str(output / 'out'), '--cache-path', str(output / 'cache'), '--skip', 'test'],
        env=os.environ | {'FOUNDRY_REMAPPINGS': '\n'.join(remappings)}, check=True, capture_output=True)
    artifact = json.loads((output / 'out/CoreMine.sol/CoreMine.json').read_text())
    from eth_utils import keccak
    layer_hash = '0x' + keccak((generated / 'PrrpChainLayer.sol').read_bytes()).hex()
    compiled_layers = [value['keccak256'] for name, value in artifact['metadata']['sources'].items()
                       if name.endswith('/PrrpChainLayer.sol')]
    assert layer_hash in compiled_layers, 'Compiler must use the exact generated named chain layer'
    return artifact['bytecode']['object']


def run(config_path):
    config = load(config_path)
    if not config.get('local_demonstration_only') or not config.get('modulus_factors_public'):
        raise ValueError('This script runs only named throwaway local demonstrations')
    output = ROOT / 'build' / config['deployment_identity']
    creation = build(config_path, output)
    recipient = address_of('Coremine local demonstration recipient')
    with tempfile.TemporaryDirectory(prefix='coremine-demo-') as temporary:
        directory = Path(temporary)
        computer = build_miner(directory / 'build')
        with LocalChain(chain_id=config['chain_id'], seconds_ahead=-3600, hardfork='cancun') as chain:
            args = constructor_arguments(config)
            deployed = chain.send({'data': creation + args.hex(), 'gas': hex(14_000_000)})
            mine = deployed['contractAddress']
            (token,) = chain.call(mine, 'token()', returns=['address'])
            assert chain.call(token, 'name()', returns=['string'])[0] == config['name']
            assert chain.call(token, 'symbol()', returns=['string'])[0] == config['symbol']
            assert chain.call(token, 'AIRDROP_CEILING()', returns=['uint256'])[0] == config['airdrop_ceiling']
            assert chain.call(token, 'creator()', returns=['address'])[0].lower() == mine.lower()
            cycles = []
            transaction_records = [{'action': 'deploy', 'cycle': None, 'epoch': None, 'receipt': deployed}]
            for cycle in range(2):
                for _ in range(4):
                    number = chain.latest_epoch(mine)
                    if number and chain.epoch(mine, number)['seed'] != bytes(32):
                        epoch = chain.epoch(mine, number)
                        if int(chain.block()['timestamp'], 16) < epoch['commit_deadline']:
                            break
                    advanced = chain.advance(mine)
                    transaction_records.append({'action': 'advance', 'cycle': cycle,
                        'latest_epoch_before': number, 'receipt': advanced})
                else:
                    raise RuntimeError('No live seeded epoch after bounded advance steps')
                epoch = chain.epoch(mine, number)
                epoch_directory = directory / f'epoch-{number}'
                epoch_directory.mkdir(mode=0o700, exist_ok=True)
                statement = ['--dir', str(epoch_directory), '--chain-id', str(config['chain_id']),
                    '--mine', mine, '--modulus', config['modulus'], '--squarings', str(config['squarings']),
                    '--rounds', str(config['primality_rounds']), '--epoch', str(number),
                    '--seed', '0x' + epoch['seed'].hex(), '--recipient', recipient,
                    '--spacing', '64', '--digit-bits', '8', '--report-every', '64']
                interrupted = None
                if cycle == 0:
                    process = subprocess.Popen([str(computer), 'run', *statement], stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE, text=True)
                    for line in process.stdout:
                        observed = json.loads(line)
                        if observed['step'] == 'saved':
                            interrupted = observed
                            process.kill()
                            break
                    process.communicate(timeout=5)
                    assert interrupted is not None, 'Interrupted process must reach a durable checkpoint'
                computed = subprocess.run([str(computer), 'run', *statement], check=True, capture_output=True, text=True)
                steps = [json.loads(line) for line in computed.stdout.splitlines()]
                resumed = next(step for step in steps if step['step'] == 'resume')
                if cycle == 0:
                    assert resumed['resumed'] and 0 < resumed['squarings_done'] < config['squarings']
                result = next(step for step in steps if step['step'] == 'result')
                committed = chain.send({'to': mine, 'data': selector('recordCommitment(uint256,bytes32)') +
                    encode(['uint256', 'bytes32'], [number, bytes.fromhex(result['commitment'][2:])]).hex(),
                    'gas': hex(1_000_000)})
                chain.rpc('evm_setNextBlockTimestamp', [epoch['commit_deadline'] + 1])
                for _ in range(3): chain.rpc('evm_mine', [])
                settled_height = chain.height() - 2
                settled = chain.block(settled_height)
                report = f'{settled_height}:{settled["hash"]}:{int(settled["timestamp"],16)}:{chain.height()}'
                proved = subprocess.run([str(computer), 'prove', *statement,
                    '--commit-deadline', str(epoch['commit_deadline']), '--settled-blocks', '2',
                    '--boundary-report', report, '--boundary-report', report],
                    check=True, capture_output=True, text=True)
                proof_steps = [json.loads(line) for line in proved.stdout.splitlines()]
                released = next(step for step in proof_steps if step['step'] == 'release')
                prime = next(step for step in proof_steps if step['step'] == 'prime')
                proof = next(step for step in proof_steps if step['step'] == 'proof')
                item = (number, recipient, bytes.fromhex(released['y'][2:]), bytes.fromhex(proof['pi'][2:]),
                    prime['hint'], 0, ZERO_ADDRESS, False, bytes(32), 0, [], b'')
                verified = chain.send({'to': mine, 'data': selector('prove(' + PROOF_TYPE + ')') +
                    encode([PROOF_TYPE], [item]).hex(), 'gas': hex(4_000_000)})
                assert chain.claim(mine, number, recipient)[0] == 1
                chain.rpc('evm_setNextBlockTimestamp', [epoch['proof_deadline'] + 1])
                chain.rpc('evm_mine', [])
                before = chain.balance_of(token, recipient)
                collected = chain.send({'to': mine, 'data': selector('collect(uint256,address)') +
                    encode(['uint256', 'address'], [number, recipient]).hex(), 'gas': hex(1_000_000)})
                reward = chain.balance_of(token, recipient) - before
                assert reward == epoch['budget']
                assert chain.claim(mine, number, recipient)[0] == 2
                assert chain.call(token, 'totalSupply()', returns=['uint256'])[0] == chain.balance_of(token, recipient)
                cycles.append({'epoch': number, 'resume': resumed, 'reward': str(reward),
                    'commitment': result['commitment'], 'prime': prime, 'proof': proof,
                    'commit_receipt': committed, 'proof_receipt': verified, 'collect_receipt': collected})
                transaction_records.extend([
                    {'action': 'commit', 'cycle': cycle, 'epoch': number, 'receipt': committed},
                    {'action': 'prove', 'cycle': cycle, 'epoch': number, 'receipt': verified},
                    {'action': 'collect', 'cycle': cycle, 'epoch': number, 'receipt': collected},
                ])
            total_supply = str(chain.call(token, 'totalSupply()', returns=['uint256'])[0])
            # Capture raw calldata/fee fields only after all existing timed work and reads.
            # A missing transaction stays None; it is not a zero-cost transaction.
            for record in transaction_records:
                record['transaction'] = chain.transaction(record['receipt']['transactionHash'])
            return {'configuration': config['deployment_identity'], 'mode': config['mode'],
                'chain_id': config['chain_id'], 'name': config['name'], 'symbol': config['symbol'],
                'mine': mine, 'token': token, 'deployment_receipt': deployed, 'cycles': cycles,
                'total_supply': total_supply, 'transaction_records': transaction_records}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('configuration', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = run(args.configuration)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'configuration': result['configuration'], 'cycles': len(result['cycles']),
                      'total_supply': result['total_supply']}))


if __name__ == '__main__':
    main()

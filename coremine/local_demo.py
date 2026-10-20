"""Mine, interrupt/resume, commit, prove and collect on a new isolated Anvil."""
import argparse
import dataclasses
import json
import os
from pathlib import Path
import subprocess
import tempfile
from eth_abi import encode
from coremine.configuration import ROOT, generate, load, constructor_arguments
from perp_miner.mine_epoch import release_rule_arguments
from perp_services.chain_settings import CHAINS, Endpoint, load_chain_settings
from perp_services.endpoint_comparison import EndpointComparison
from scripts.perp_miner_local_chain import LocalChain, PROOF_TYPE, ZERO_ADDRESS, address_of, build_miner, selector


class CostJournal:
    """Opt-in local cost evidence, not a transaction retry or worker-recovery mechanism.

    Use a NEW path in an existing directory. Complete fsynced JSONL records are recoverable
    after abort; an incomplete trailing line is not an outcome. An intent without a returned
    hash is uncertain, never safe to retry on this evidence alone. Existing journals are not
    reopened/overwritten. IO and extra reads affect only opt-in runs and must be matched in
    comparisons. Native value transfers/refunds are separate from receipt gas fees; absent
    raw values/prices/refund measurements remain unknown rather than invented zeroes.
    """
    def __init__(self, path, configuration):
        self.path, self.configuration = Path(path), str(configuration)
        self.sequence, self.action_context = 0, {}

    def __enter__(self):
        descriptor = os.open(self.path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        self.file = os.fdopen(descriptor, 'a', encoding='utf8')
        try:
            directory = os.open(self.path.parent, os.O_RDONLY | os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
            self.record('run_started', {'version': 1, 'configuration_path': self.configuration,
                'fee_unit': 'wei', 'token_unit': 'configured token base units', 'automatic_retry': False,
                'native_value_accounting': 'observed transfers are not assumed to be deposits or refunds'})
        except BaseException:
            self.file.close()
            raise
        return self

    def __exit__(self, kind, failure, traceback):
        capture_failure = None
        try:
            if failure is None:
                self.record('demo_actions_completed', {})
            else:
                self.record('run_aborted', {'error_type': kind.__name__, 'error': str(failure),
                    'transaction_hash': getattr(failure, 'transaction_hash', None),
                    'receipt': getattr(failure, 'receipt', None)})
        except Exception as problem:
            if failure is None:
                capture_failure = problem
            else:
                failure.add_note(f'Cost journal abort record also failed: {problem}')
        try:
            self.file.close()
        except Exception as problem:
            if failure is not None:
                failure.add_note(f'Cost journal close also failed: {problem}')
            elif capture_failure is not None:
                capture_failure.add_note(f'Cost journal close also failed: {problem}')
            else:
                raise
        if capture_failure is not None:
            raise capture_failure
        return False

    def record(self, kind, data):
        self.file.write(json.dumps({'sequence': self.sequence, 'kind': kind, **self.action_context, **data}) + '\n')
        self.file.flush()
        os.fsync(self.file.fileno())
        self.sequence += 1

    def context(self, action, *, cycle, epoch=None, latest_epoch_before=None):
        if action not in ('deploy', 'advance', 'commit', 'prove', 'collect'):
            raise ValueError('Unknown demo transaction action')
        self.action_context = {'action': action, 'cycle': cycle, 'epoch': epoch,
            'latest_epoch_before': latest_epoch_before, 'action_category': 'setup' if action == 'deploy' else 'execution'}

    @staticmethod
    def quantity(raw):
        if not isinstance(raw, str) or not raw.startswith('0x'):
            return None
        try:
            value = int(raw, 16)
            return value if value >= 0 else None
        except ValueError:
            return None

    def observe(self, chain, kind, data):
        if kind != 'mined':
            self.record(kind, data)
            return
        receipt = data['receipt']
        used, price = self.quantity(receipt.get('gasUsed')), self.quantity(receipt.get('effectiveGasPrice'))
        failed = receipt['status'] != '0x1'
        self.record(kind, data | {'status': 'failed' if failed else 'succeeded',
            'category': 'failure' if failed else self.action_context['action_category'],
            'fee_wei': str(used * price) if used is not None and price is not None else None})
        # Persist the real receipt before an optional reader can fail or the process can stop.
        transaction, read_error = None, None
        try:
            transaction = chain.transaction(data['transaction_hash'])
        except Exception as problem:
            read_error = f'{type(problem).__name__}: {problem}'
        value = self.quantity(transaction.get('value')) if isinstance(transaction, dict) else None
        self.record('transaction_details', {'transaction_hash': data['transaction_hash'], 'transaction': transaction,
            'read_error': read_error, 'native_value_wei': str(value) if value is not None else None,
            'native_deposit_wei': None, 'native_refund_wei': None})


EVM_CHAIN_LAYER = ROOT / 'contracts/perp/chains/evm'


def build(config_path, output):
    generated = generate(config_path, output / 'chain')
    remappings = [
        '@openzeppelin/contracts/=' + str(ROOT / 'tutorial/contracts/lib/openzeppelin-contracts/contracts') + '/',
        'chain-layer/=' + str(EVM_CHAIN_LAYER) + '/',
        'chain-configuration/=' + str(generated) + '/',
    ]
    subprocess.run(['forge', 'build', '--root', str(ROOT / 'contracts/perp'), '--offline',
        '--out', str(output / 'out'), '--cache-path', str(output / 'cache'), '--skip', 'test'],
        env=os.environ | {'FOUNDRY_REMAPPINGS': '\n'.join(remappings)}, check=True, capture_output=True)
    artifact = json.loads((output / 'out/CoreMine.sol/CoreMine.json').read_text())
    from eth_utils import keccak
    compiled = {Path(name).name: value['keccak256'] for name, value in artifact['metadata']['sources'].items()
                if Path(name).name in ('ChainLayer.sol', 'ChainConfiguration.sol')}
    expected = {'ChainLayer.sol': '0x' + keccak((EVM_CHAIN_LAYER / 'ChainLayer.sol').read_bytes()).hex(),
                'ChainConfiguration.sol': '0x' + keccak((generated / 'ChainConfiguration.sol').read_bytes()).hex()}
    assert compiled == expected, 'Compiler must use the generic EVM layer and the exact generated configuration'
    return artifact['bytecode']['object']


def demo_settings(chain_id, url):
    """The local chain's settings file with the demonstration's own chain number and Anvil: its settlement rule
    is the one the proof boundary is decided by."""
    return dataclasses.replace(load_chain_settings(CHAINS / 'local.json'), chain_id=chain_id,
                               endpoints=(Endpoint(url, 'this demonstration\'s own Anvil', True),))


def run(config_path, *, cost_journal=None):
    if cost_journal is None:
        return _run(config_path)
    with CostJournal(cost_journal, config_path) as journal:
        return _run(config_path, journal)


def _run(config_path, journal=None):
    config = load(config_path)
    if not config.get('local_demonstration_only') or not config.get('modulus_factors_public'):
        raise ValueError('This script runs only named throwaway local demonstrations')
    if journal is not None:
        journal.record('configuration', {'configuration': config})
    output = ROOT / 'build' / config['deployment_identity']
    creation = build(config_path, output)
    recipient = address_of('Coremine local demonstration recipient')
    with tempfile.TemporaryDirectory(prefix='coremine-demo-') as temporary:
        directory = Path(temporary)
        computer = build_miner(directory / 'build')
        options = {'transaction_observer': journal.observe} if journal is not None else {}
        with LocalChain(chain_id=config['chain_id'], seconds_ahead=-3600, hardfork='cancun', **options) as chain:
            args = constructor_arguments(config)
            if journal is not None:
                journal.context('deploy', cycle=None)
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
                    if journal is not None:
                        journal.context('advance', cycle=cycle, latest_epoch_before=number)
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
                if journal is not None:
                    journal.context('commit', cycle=cycle, epoch=number)
                committed = chain.send({'to': mine, 'data': selector('recordCommitment(uint256,bytes32)') +
                    encode(['uint256', 'bytes32'], [number, bytes.fromhex(result['commitment'][2:])]).hex(),
                    'gas': hex(1_000_000)})
                chain.rpc('evm_setNextBlockTimestamp', [epoch['commit_deadline'] + 1])
                for _ in range(3): chain.rpc('evm_mine', [])
                settings = demo_settings(config['chain_id'], chain.url)
                boundary = EndpointComparison(settings).deadline_passed(epoch['commit_deadline'])
                assert boundary.passed, 'A settled block at or after the commitment deadline must exist'
                proved = subprocess.run([str(computer), 'prove', *statement,
                    '--commit-deadline', str(epoch['commit_deadline']), *release_rule_arguments(settings, boundary)],
                    check=True, capture_output=True, text=True)
                proof_steps = [json.loads(line) for line in proved.stdout.splitlines()]
                released = next(step for step in proof_steps if step['step'] == 'release')
                prime = next(step for step in proof_steps if step['step'] == 'prime')
                proof = next(step for step in proof_steps if step['step'] == 'proof')
                item = (number, recipient, bytes.fromhex(released['y'][2:]), bytes.fromhex(proof['pi'][2:]),
                    prime['hint'], 0, ZERO_ADDRESS, False, bytes(32), 0, [], b'')
                if journal is not None:
                    journal.context('prove', cycle=cycle, epoch=number)
                verified = chain.send({'to': mine, 'data': selector('prove(' + PROOF_TYPE + ')') +
                    encode([PROOF_TYPE], [item]).hex(), 'gas': hex(4_000_000)})
                assert chain.claim(mine, number, recipient)[0] == 1
                chain.rpc('evm_setNextBlockTimestamp', [epoch['proof_deadline'] + 1])
                chain.rpc('evm_mine', [])
                before = chain.balance_of(token, recipient)
                if journal is not None:
                    journal.context('collect', cycle=cycle, epoch=number)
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
    parser.add_argument('--cost-journal', type=Path, help='New durable cost JSONL in an existing directory (opt-in)')
    args = parser.parse_args()
    if args.cost_journal is not None and args.cost_journal.resolve() == args.out.resolve():
        parser.error('--cost-journal and --out must be different paths')
    result = run(args.configuration, cost_journal=args.cost_journal)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'configuration': result['configuration'], 'cycles': len(result['cycles']),
                      'total_supply': result['total_supply']}))


if __name__ == '__main__':
    main()

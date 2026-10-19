"""Real independent EVM currencies, exercised through native work and transactions."""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from eth_abi import encode
from coremine.configuration import constructor_arguments, generate, load
from coremine.local_demo import run
from scripts.perp_miner_local_chain import LocalChain, PROOF_TYPE, ZERO_ADDRESS, address_of, build_miner, selector

ROOT = Path(__file__).resolve().parents[1]


class IndependentNativeJourneys(unittest.TestCase):
    def test_named_prrp_and_copper_currencies_mine_resume_prove_collect_and_continue(self):
        outcomes = []
        for name in ('prrp-local', 'copper-local'):
            with self.subTest(configuration=name):
                outcome = run(ROOT / 'configurations' / f'{name}.json')
                self.assertEqual(outcome['mode'], 'independent-native')
                self.assertEqual(len(outcome['cycles']), 2)
                self.assertTrue(outcome['cycles'][0]['resume']['resumed'])
                self.assertGreater(outcome['cycles'][0]['resume']['squarings_done'], 0)
                for cycle in outcome['cycles']:
                    for stage in ('commit_receipt', 'proof_receipt', 'collect_receipt'):
                        self.assertEqual(cycle[stage]['status'], '0x1')
                self.assertEqual(int(outcome['total_supply']), sum(int(cycle['reward']) for cycle in outcome['cycles']))
                outcomes.append(outcome)
        self.assertEqual([row['chain_id'] for row in outcomes], [31337, 31338])
        self.assertEqual([row['symbol'] for row in outcomes], ['PRRP', 'COPR'])
        self.assertNotEqual(outcomes[0]['total_supply'], outcomes[1]['total_supply'])


@unittest.skipUnless(os.environ.get('COREMINE_COST_BASELINE_ROOT'),
                     'Optional counterfactual cost fixture requires an immutable 5fae checkout; cost remains unqualified')
class CounterfactualNativeCosts(unittest.TestCase):
    """CODE-REPLACEMENT GAS FIXTURE, not two untouched deployments or live evidence.

    UNRUN source proposal. Supply an existing clean baseline checkout; this test never
    creates/fetches Git histories. Preparation and comparison branches are reverted: their
    fees must not be summed as one incurred lifecycle. The same authentic work/seed/proof
    and cold transaction inputs are replayed, not a signer/trusted-verifier substitute.
    Failure/recovery, paid routes, full suites and deployment amortization remain separate.
    """
    BASE = '5faedae0d944ab17ffaed4be66dfbb88d493dc46'
    HELPER = '05ebe0657db5bb13171cabaa9dfb026619a0f669a09ec48f37ee663ce78a74f7'
    PRICE = 2_000_000_000

    @staticmethod
    def sha(data):
        return hashlib.sha256(data).hexdigest()

    def checked(self, command, *, env=None):
        result = subprocess.run(command, env=env, capture_output=True, text=True)
        print(json.dumps({'child_command': command, 'exit': result.returncode,
                          'stdout': result.stdout, 'stderr': result.stderr}), flush=True)
        result.check_returncode()  # Terminal exit is retained before any output parsing.
        return result

    def compatibility(self, baseline):
        self.assertEqual(subprocess.check_output(['git', '-C', str(baseline), 'rev-parse', 'HEAD'], text=True).strip(),
                         self.BASE)
        subprocess.run(['git', '-C', str(baseline), 'diff', '--exit-code', 'HEAD'], check=True, capture_output=True)
        source = 'contracts/perp/src/core/CoreMine.sol'
        self.assertEqual(self.sha((ROOT / source).read_bytes()), self.HELPER)
        # The only permitted production difference is this function's docs/body/visibility.
        def omit_helper(text):
            begin = text.index('    /// The built-in modular exponentiation with a modulus of 256 bytes:')
            end = text.index('    /// The built-in modular exponentiation on three 32-byte numbers.', begin)
            return text[:begin] + text[end:]
        self.assertEqual(omit_helper((baseline / source).read_text()), omit_helper((ROOT / source).read_text()))
        paths = subprocess.check_output(['git', '-C', str(baseline), 'ls-tree', '-r', '--name-only', self.BASE,
            'contracts/perp/src', 'contracts/perp/configurations', 'tutorial/contracts/lib/openzeppelin-contracts',
            'contracts/perp/foundry.toml', 'coremine/configuration.py', 'perp_miner/Makefile', 'perp_miner/src'],
            text=True).splitlines()
        for path in paths:
            if path != source:
                self.assertEqual((baseline / path).read_bytes(), (ROOT / path).read_bytes(), path)
        return {'baseline': self.BASE, 'candidate_head': subprocess.check_output(
            ['git', '-C', str(ROOT), 'rev-parse', 'HEAD'], text=True).strip(),
            'outside_helper_source_equal': True, 'equal_source_paths': paths}

    def compile_variant(self, repo, config, output, chain_layer):
        remappings = [
            '@openzeppelin/contracts/=' + str(repo / 'tutorial/contracts/lib/openzeppelin-contracts/contracts') + '/',
            'prrp-chain/=' + str(chain_layer) + '/',
            'prrp-release/=' + str(repo / 'contracts/perp/src/chains/hyperevm/releases/testnet') + '/',
            'prrp-chain-facts/=' + str(repo / 'contracts/perp/test/chains/facts/hyperevm') + '/',
            'core-chain-rules/=' + str(repo / 'contracts/perp/src/chains/common') + '/',
        ]
        command = ['forge', 'build', '--root', str(repo / 'contracts/perp'), '--offline', '--skip', 'test',
                   '--out', str(output / 'out'), '--cache-path', str(output / 'cache'),
                   '--extra-output', 'storageLayout']
        built = self.checked(command, env=os.environ | {'FOUNDRY_REMAPPINGS': '\n'.join(remappings)})
        raw_artifacts = {}
        for name in ('CoreMine', 'CoreToken'):
            artifact_path = output / 'out' / f'{name}.sol' / f'{name}.json'
            raw = artifact_path.read_bytes()
            raw_artifacts[name] = raw
            print(json.dumps({'compiler_artifact_before_parsing': str(artifact_path),
                'source_root': str(repo), 'variant': output.name, 'configuration': config,
                'contract': name, 'bytes': len(raw), 'sha256': self.sha(raw),
                'raw_json_utf8': raw.decode('utf-8')}), flush=True)
        artifacts = {name: json.loads(raw) for name, raw in raw_artifacts.items()}
        layers = [value['keccak256'] for name, value in artifacts['CoreMine']['metadata']['sources'].items()
                  if name.endswith('/PrrpChainLayer.sol')]
        from eth_utils import keccak
        self.assertIn('0x' + keccak((chain_layer / 'PrrpChainLayer.sol').read_bytes()).hex(), layers)
        return artifacts, {'command': command, 'stdout': built.stdout, 'stderr': built.stderr,
            'config': config, 'compiled': {name: {'creation_sha256': self.sha(bytes.fromhex(
                artifact['bytecode']['object'].removeprefix('0x'))), 'compiled_runtime_template_sha256': self.sha(
                bytes.fromhex(artifact['deployedBytecode']['object'].removeprefix('0x'))),
                'abi': artifact['abi'], 'normalized_storage_layout': self.layout(artifact)}
                for name, artifact in artifacts.items()}}

    def layout(self, artifact):
        layout = artifact['storageLayout']
        def describe(type_id):
            spec = layout['types'][type_id]
            result = {key: spec[key] for key in ('encoding', 'label', 'numberOfBytes')}
            for key in ('key', 'value', 'base'):
                if key in spec:
                    result[key] = describe(spec[key])
            if 'members' in spec:
                result['members'] = [field(member) for member in spec['members']]
            return result
        def field(item):
            return {key: item[key] for key in ('label', 'slot', 'offset')} | {'type': describe(item['type'])}
        return [field(item) for item in layout['storage']]

    def runtime(self, chain, address, artifact):
        code = chain.rpc('eth_getCode', [address, 'latest'])
        print(json.dumps({'runtime_observation_before_assertions': address, 'actual_code': code}), flush=True)
        actual = bytes.fromhex(code[2:])
        template = bytes.fromhex(artifact['deployedBytecode']['object'].removeprefix('0x'))
        self.assertEqual(len(actual), len(template))
        stripped, words = bytearray(actual), []
        for references in artifact['deployedBytecode']['immutableReferences'].values():
            values = [actual[item['start']:item['start'] + item['length']] for item in references]
            self.assertTrue(values)
            self.assertTrue(all(value == values[0] for value in values))
            words.append(values[0].hex())
            for item in references:
                stripped[item['start']:item['start'] + item['length']] = bytes(item['length'])
        self.assertEqual(bytes(stripped), template, 'actual constructor output matches its exact compiled template')
        return {'code': code, 'sha256': self.sha(actual), 'bytes': len(actual), 'immutable_values': sorted(words)}

    def state(self, chain, mine, token, recipient):
        def account(address):
            proof = chain.rpc('eth_getProof', [address, [], 'latest'])
            return {key: proof[key] for key in ('storageHash', 'nonce', 'balance')}
        return {'mine_storage': account(mine), 'token_storage': account(token),
            'mine_bindings': {name: chain.call(mine, name + '()', returns=[kind])[0] for name, kind in
                [('modulus', 'bytes'), ('modulusId', 'bytes32'), ('squarings', 'uint256'),
                 ('workWindow', 'uint256'), ('proofWindow', 'uint256'), ('epochBudget', 'uint256'),
                 ('eraLength', 'uint256'), ('primalityRounds', 'uint256'), ('earliestStart', 'uint256'),
                 ('token', 'address')]},
            'token_bindings': {name: chain.call(token, name + '()', returns=[kind])[0] for name, kind in
                [('name', 'string'), ('symbol', 'string'), ('decimals', 'uint8'), ('creator', 'address'),
                 ('epochBudget', 'uint256'), ('workWindow', 'uint256'), ('eraLength', 'uint256'),
                 ('earliestStart', 'uint256'), ('airdropRoot', 'bytes32'), ('AIRDROP_CEILING', 'uint256')]},
            'epoch': chain.epoch(mine, 1), 'latest_epoch': chain.latest_epoch(mine),
            'seeded_count': chain.call(mine, 'seededCount()', returns=['uint256'])[0],
            'claim': chain.claim(mine, 1, recipient), 'recipient_balance': chain.balance_of(token, recipient),
            'total_supply': chain.call(token, 'totalSupply()', returns=['uint256'])[0],
            'mined_total': chain.call(token, 'minedTotal()', returns=['uint256'])[0],
            'airdropped_total': chain.call(token, 'airdroppedTotal()', returns=['uint256'])[0]}

    def send(self, chain, action, request, timestamp):
        chain.rpc('evm_setNextBlockTimestamp', [timestamp])
        request = request | {'gasPrice': hex(self.PRICE)}
        payer = chain.accounts[0]
        before = int(chain.rpc('eth_getBalance', [payer, 'latest']), 16)
        try:
            receipt = chain.send(request)
        except Exception as failure:
            print(json.dumps({'send_failed': action, 'request': request, 'error': str(failure),
                'transaction_hash': getattr(failure, 'transaction_hash', None),
                'receipt': getattr(failure, 'receipt', None)}), flush=True)
            raise
        transaction = chain.transaction(receipt['transactionHash'])
        print(json.dumps({'transaction_observation_before_assertions': action, 'request': request,
                          'receipt': receipt, 'transaction': transaction, 'payer_before': str(before)}), flush=True)
        self.assertEqual(transaction['hash'], receipt['transactionHash'])
        self.assertEqual(transaction['blockHash'], receipt['blockHash'])
        self.assertEqual(transaction['input'], request['data'])
        self.assertEqual(transaction['from'].lower(), payer.lower())
        self.assertGreater(int(transaction['r'], 16), 0)
        self.assertGreater(int(transaction['s'], 16), 0)
        self.assertEqual(int(transaction['chainId'], 16), int(chain.rpc('eth_chainId', []), 16))
        self.assertIn(transaction.get('accessList'), (None, []), 'same empty access list/cold transaction context')
        self.assertEqual(int(receipt['effectiveGasPrice'], 16), self.PRICE)
        self.assertEqual(int(chain.block(int(receipt['blockNumber'], 16))['timestamp'], 16), timestamp)
        after = int(chain.rpc('eth_getBalance', [payer, 'latest']), 16)
        fee = int(receipt['gasUsed'], 16) * self.PRICE
        self.assertEqual(before - after, fee)
        return {'action': action, 'request': request, 'receipt': receipt, 'transaction': transaction,
                'payer_before': str(before), 'payer_after': str(after), 'fee_wei': str(fee),
                'gas_refund_breakdown': None, 'deposit_refund_attribution': None}

    def test_both_currencies_share_one_authentic_full_work_statement_across_runtime_branches(self):
        baseline = Path(os.environ['COREMINE_COST_BASELINE_ROOT']).resolve()
        provenance = self.compatibility(baseline)
        self.assertTrue(Path(os.environ['TMPDIR']).resolve().is_relative_to(Path.home()), 'HOME-disk TMPDIR required')
        # Existing build/native helpers only; later eligible execution must provide a HOME TMPDIR.
        with tempfile.TemporaryDirectory(prefix='coremine-counterfactual-') as temporary:
            directory = Path(temporary)
            computer = build_miner(directory / 'native')
            native = computer.read_bytes()
            for name in ('prrp-local', 'copper-local'):
                config_path = ROOT / 'configurations' / f'{name}.json'
                self.assertEqual(config_path.read_bytes(), (baseline / 'configurations' / f'{name}.json').read_bytes())
                config = load(config_path)
                self.assertTrue(config['local_demonstration_only'] and config['modulus_factors_public'])
                self.assertEqual((config['squarings'], config['primality_rounds']), (65536, 64))
                self.assertEqual((config['work_window'], config['proof_window']), (10, 14))
                chain_layer = generate(config_path, directory / name / 'chain')
                builds = {variant: self.compile_variant(repo, config, directory / name / variant, chain_layer)
                          for variant, repo in (('baseline', baseline), ('candidate', ROOT))}
                for contract in ('CoreMine', 'CoreToken'):
                    self.assertEqual(builds['baseline'][0][contract]['abi'], builds['candidate'][0][contract]['abi'])
                    self.assertEqual(self.layout(builds['baseline'][0][contract]),
                                     self.layout(builds['candidate'][0][contract]))
                recipient = address_of('Coremine matched counterfactual recipient')
                with LocalChain(chain_id=config['chain_id'], hardfork='cancun', seconds_ahead=-3600) as chain:
                    chain.rpc('evm_setIntervalMining', [0])
                    chain.rpc('evm_setAutomine', [True])
                    deploy_time = int(chain.block()['timestamp'], 16) + 1
                    deployments = {}
                    # Candidate deployment is a reverted observation; baseline deployment then
                    # creates the genuinely seeded shared bank. Same deployer, nonce and inputs.
                    for variant in ('candidate', 'baseline'):
                        snapshot = chain.rpc('evm_snapshot', [])
                        creation = builds[variant][0]['CoreMine']['bytecode']['object']
                        deployment = self.send(chain, 'deploy', {'data': creation + constructor_arguments(config).hex(),
                                               'gas': hex(14_000_000)}, deploy_time)
                        mine = deployment['receipt']['contractAddress']
                        token = chain.call(mine, 'token()', returns=['address'])[0]
                        deployments[variant] = {'receipt_record': deployment, 'mine': mine, 'token': token,
                            'mine_runtime': self.runtime(chain, mine, builds[variant][0]['CoreMine']),
                            'token_runtime': self.runtime(chain, token, builds[variant][0]['CoreToken']),
                            'initial_state': self.state(chain, mine, token, recipient)}
                        if variant == 'candidate':
                            self.assertTrue(chain.rpc('evm_revert', [snapshot]))
                    a, b = deployments['baseline'], deployments['candidate']
                    for key in ('mine', 'token', 'initial_state'):
                        self.assertEqual(a[key], b[key])
                    for key in ('mine_runtime', 'token_runtime'):
                        self.assertEqual(a[key]['immutable_values'], b[key]['immutable_values'])
                    setup = [self.send(chain, 'advance-start', {'to': mine, 'data': selector('advance()'),
                             'gas': hex(1_000_000)}, deploy_time + 1),
                             self.send(chain, 'advance-seed', {'to': mine, 'data': selector('advance()'),
                             'gas': hex(1_000_000)}, deploy_time + 2)]
                    epoch = chain.epoch(mine, 1)
                    self.assertNotEqual(epoch['seed'], bytes(32))
                    work_directory = directory / name / 'work'
                    statement = ['--dir', str(work_directory), '--chain-id', str(config['chain_id']), '--mine', mine,
                        '--modulus', config['modulus'], '--squarings', '65536', '--rounds', '64', '--epoch', '1',
                        '--seed', '0x' + epoch['seed'].hex(), '--recipient', recipient,
                        '--spacing', '64', '--digit-bits', '8', '--report-every', '64']
                    computation = self.checked([str(computer), 'run', *statement])
                    result = next(item for item in map(json.loads, computation.stdout.splitlines()) if item['step'] == 'result')
                    commit = {'to': mine, 'data': selector('recordCommitment(uint256,bytes32)') + encode(
                        ['uint256', 'bytes32'], [1, bytes.fromhex(result['commitment'][2:])]).hex(), 'gas': hex(1_000_000)}
                    # Real proof preparation is a disclosed time-travel branch, not an untouched
                    # live miner or a post-window choice/retrofit of the commitment.
                    snapshot = chain.rpc('evm_snapshot', [])
                    prepared_commit = self.send(chain, 'proof-preparation-commit', commit, epoch['start'] + 2)
                    chain.rpc('evm_setNextBlockTimestamp', [epoch['commit_deadline'] + 1])
                    for _ in range(3):
                        chain.rpc('evm_mine', [])
                    height = chain.height() - 2
                    boundary = chain.block(height)
                    report = f'{height}:{boundary["hash"]}:{int(boundary["timestamp"],16)}:{chain.height()}'
                    proved = self.checked([str(computer), 'prove', *statement, '--commit-deadline',
                        str(epoch['commit_deadline']), '--settled-blocks', '2', '--boundary-report', report,
                        '--boundary-report', report])
                    steps = {item['step']: item for item in map(json.loads, proved.stdout.splitlines())}
                    self.assertTrue(chain.rpc('evm_revert', [snapshot]))
                    proof = (1, recipient, bytes.fromhex(steps['release']['y'][2:]),
                        bytes.fromhex(steps['proof']['pi'][2:]), steps['prime']['hint'],
                        0, ZERO_ADDRESS, False, bytes(32), 0, [], b'')
                    requests = [('commit', commit, epoch['start'] + 2),
                        ('prove', {'to': mine, 'data': selector('prove(' + PROOF_TYPE + ')') +
                         encode([PROOF_TYPE], [proof]).hex(), 'gas': hex(4_000_000)}, epoch['commit_deadline'] + 1),
                        ('collect', {'to': mine, 'data': selector('collect(uint256,address)') +
                         encode(['uint256', 'address'], [1, recipient]).hex(), 'gas': hex(1_000_000)}, epoch['proof_deadline'] + 1)]
                    shared_state = self.state(chain, mine, token, recipient)
                    branches = {}
                    for variant in ('baseline', 'candidate'):
                        snapshot = chain.rpc('evm_snapshot', [])
                        for address, field in ((mine, 'mine_runtime'), (token, 'token_runtime')):
                            chain.place_code(address, deployments[variant][field]['code'])
                            self.assertEqual(chain.rpc('eth_getCode', [address, 'latest']), deployments[variant][field]['code'])
                        self.assertEqual(self.state(chain, mine, token, recipient), shared_state,
                                         'code replacement preserves whole storage hashes, nonce/balance and domain state')
                        records = []
                        for action, request, timestamp in requests:
                            records.append(self.send(chain, action, request, timestamp))
                            records[-1]['state_after'] = self.state(chain, mine, token, recipient)
                            print(json.dumps({'branch': variant, 'action': action, 'record_before_assertions': records[-1]},
                                             default=lambda value: '0x' + value.hex()), flush=True)
                            if action == 'commit':
                                self.assertTrue(chain.call(mine, 'commitmentRecorded(uint256,bytes32)',
                                    ['uint256', 'bytes32'], [1, bytes.fromhex(result['commitment'][2:])], ['bool'])[0])
                            if action == 'prove':
                                self.assertEqual(records[-1]['state_after']['claim'], (1, 0, ZERO_ADDRESS))
                                self.assertEqual(records[-1]['state_after']['epoch']['count'], 1)
                                self.assertEqual(records[-1]['state_after']['total_supply'], 0)
                            if action == 'collect':
                                self.assertEqual(records[-1]['state_after']['claim'], (2, 0, ZERO_ADDRESS))
                                for field in ('recipient_balance', 'total_supply', 'mined_total'):
                                    self.assertEqual(records[-1]['state_after'][field], epoch['budget'])
                        branches[variant] = records
                        self.assertTrue(chain.rpc('evm_revert', [snapshot]))
                    for baseline_record, candidate_record in zip(branches['baseline'], branches['candidate']):
                        self.assertEqual(baseline_record['request'], candidate_record['request'])
                        self.assertEqual(baseline_record['transaction']['hash'], candidate_record['transaction']['hash'],
                                         'identical signed transaction payload; block hashes/gasUsed may differ')
                        self.assertEqual(baseline_record['state_after'], candidate_record['state_after'])
                    delta = sum(int(r['receipt']['gasUsed'], 16) for r in branches['baseline']) - sum(
                        int(r['receipt']['gasUsed'], 16) for r in branches['candidate'])
                    deploy_extra = int(b['receipt_record']['receipt']['gasUsed'], 16) - int(a['receipt_record']['receipt']['gasUsed'], 16)
                    print(json.dumps({'scope': 'COUNTERFACTUAL runtime replacement, NOT untouched/live deployments',
                        'configuration': config, 'provenance': provenance, 'builds': {k: v[1] for k, v in builds.items()},
                        'deployments_separate_branches_NOT_additive': deployments, 'common_setup': setup,
                        'shared_seeded_state': shared_state, 'proof_preparation_reverted': {'commit': prepared_commit,
                            'boundary_block': boundary, 'boundary_report': report, 'run_stdout': computation.stdout,
                            'run_stderr': computation.stderr, 'prove_stdout': proved.stdout, 'prove_stderr': proved.stderr},
                        'matched_branches_NOT_additive': branches, 'matched_claim_gas_delta': delta,
                        'additional_deployment_gas': deploy_extra,
                        'gas_break_even_claims_if_positive_gain': max(0, (deploy_extra + delta - 1) // delta) if delta > 0 else None,
                        'break_even_limit': 'conditional deployment-only gas formula assuming equal shared setup; '
                            'variant setup delta/failure/recovery/operational amortization unqualified; NOT economic acceptance',
                        'native_binary': {'sha256': self.sha(native), 'bytes': len(native), 'hex': native.hex()}},
                        default=lambda value: '0x' + value.hex()))

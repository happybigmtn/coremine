"""The seams an installed package builds its miner on (upstreamed from PRRP by Coremine ticket 10).

PRRP's installed package runs the miner of `perp_miner/mine_epoch.py` and `perp_miner/keep_mining.py` inside its
own checked runtime: it constructs `Run` and `Mining` with `checked_runtime=` (the object that verifies the
settings and the mine and gives the guarded transports), lets a first run pay from the recipient's own key with
`allow_recipient_sender=True`, keeps its chain check live while the computing program prints nothing with
`compute(..., check=)`, records every step with `compute(..., observe=)`, and starts separate views of the same
endpoints with `EndpointComparison.independent()`.

Nothing here opens a connection: every endpoint is a stand-in that answers `eth_chainId`, and the computing
program is a stand-in script that prints the steps of a run.
"""
import contextlib
import io
import json
import os
import secrets
import stat
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'perp_miner'))

from eth_account import Account  # noqa: E402

import keep_mining  # noqa: E402
import mine_epoch  # noqa: E402
from perp_services.chain_settings import CHAINS, load_chain_settings  # noqa: E402
from perp_services.endpoint_comparison import EndpointComparison  # noqa: E402

LOCAL = CHAINS / 'local.json'
MINE = '0x' + '11' * 20


def chain_endpoint(chain_id):
    def rpc(method, params):
        if method == 'eth_chainId':
            return hex(chain_id)
        if method == 'eth_estimateGas':
            return hex(50_000)
        if method == 'eth_gasPrice':
            return hex(7)
        if method == 'eth_getBlockByNumber':
            return dict(number='0x10', timestamp='0x1000', hash='0x' + '10' * 32, parentHash='0x' + '0f' * 32)
        raise AssertionError(f'no read is expected here: {method}')
    return rpc


class CheckedRuntime:
    """A stand-in for the installed package's checked runtime: it records what it verified."""

    def __init__(self, chain_id):
        self.chain_id, self.verified = chain_id, []

    def verify(self, *, settings, mine):
        self.verified.append((settings.chain_id, mine))

    def transport(self, url, guard=None):
        return chain_endpoint(self.chain_id)


class Fixture(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix='miner-runtime-seams-'))
        self.addCleanup(lambda: __import__('shutil').rmtree(self.dir, ignore_errors=True))
        self.key = '0x' + secrets.token_hex(32)
        self.address = Account.from_key(self.key).address
        self.key_file = self.dir / 'sending.key'
        self.key_file.write_text(self.key)
        self.key_file.chmod(0o600)

    def args(self, recipient, **more):
        parser = mine_epoch.options('test')
        args = parser.parse_args(['--settings', str(LOCAL), '--mine', MINE, '--recipient', recipient,
                                  '--sending-key-file', str(self.key_file), '--dir', str(self.dir / 'values')])
        for name, value in more.items():
            setattr(args, name, value)
        return args

    def computer(self, body):
        """A stand-in computing program: `body` is Python run as `run`."""
        program = self.dir / 'computer'
        program.write_text(f'#!{sys.executable}\nimport json, sys, time\n' + textwrap.dedent(body))
        program.chmod(stat.S_IRWXU)
        return program


class RecipientSenderTests(Fixture):
    def test_without_the_opt_in_a_sending_key_of_the_recipient_is_refused(self):
        with self.assertRaises(mine_epoch.Refused) as refused:
            mine_epoch.Run(self.args(self.address), checked_runtime=CheckedRuntime(31337))
        self.assertEqual((refused.exception.fields['code'], refused.exception.fields['field']),
                         ('invalid_field', 'sending-key-file'))

    def test_the_checked_runtime_may_let_a_first_run_pay_from_the_recipients_key(self):
        runtime = CheckedRuntime(31337)
        run = mine_epoch.Run(self.args(self.address), checked_runtime=runtime, allow_recipient_sender=True)
        self.assertEqual(run.account.address, self.address)
        self.assertEqual(runtime.verified, [(31337, MINE)])

    def test_the_opt_in_without_the_checked_runtime_is_refused(self):
        with self.assertRaises(mine_epoch.Refused) as refused:
            mine_epoch.Run(self.args(self.address), allow_recipient_sender=True)
        self.assertEqual((refused.exception.fields['code'], refused.exception.fields['field']),
                         ('invalid_field', 'sending-key-file'))
        self.assertIn('checked package runtime', refused.exception.fields['detail'])

    def test_keep_mining_passes_the_runtime_through(self):
        runtime = CheckedRuntime(31337)
        mining = keep_mining.Mining(self.args(self.address, highest_gas_price=None, seconds_per_squaring=None,
                                              least_margin_percent=10, collections_per_call=None,
                                              highest_gas_price_multiple=3, epochs=None),
                                    checked_runtime=runtime, allow_recipient_sender=True)
        self.assertIs(mining.checked_runtime, runtime)
        self.assertEqual(mining.account.address, self.address)


class SendTransactionTests(Fixture):
    """`send_transaction=` replaces the sender's hand-over and wait with the installed client's own replacement
    policy; the limit and the first bid are still the sender's."""

    def test_the_installed_client_is_given_the_senders_limit_and_first_bid_and_its_answer_is_the_outcome(self):
        handed = []

        def send_transaction(account, action, to, data, gas, gas_price, until):
            handed.append((account.address, action, to, data[:10], gas, gas_price, until))
            return '0x' + 'ab' * 32, None
        run = mine_epoch.Run(self.args('0x' + '22' * 20), checked_runtime=CheckedRuntime(31337),
                             send_transaction=send_transaction)
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            receipt = run.send('advance', 'advance()', until=1234)
        self.assertIsNone(receipt)
        self.assertEqual(handed, [(self.address, 'advance', MINE, '0x' + mine_epoch.selector('advance()').hex(),
                                   2 * 50_000 + 200_000, 2 * 7, 1234)])
        self.assertEqual(run.unconfirmed, '0x' + 'ab' * 32)
        said = json.loads(printed.getvalue())
        self.assertEqual((said['step'], said['code'], said['sent']), ('sent', 'sent_unconfirmed', 'sent_unknown'))


class ComputeTests(Fixture):
    def run_with(self, program, **more):
        run = mine_epoch.Run(self.args('0x' + '22' * 20, computer=program, **more),
                             checked_runtime=CheckedRuntime(31337))
        run.fixed = dict(modulus='0x' + 'ff' * 256, squarings=16, rounds=4)
        return run

    def compute(self, run, **hooks):
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            try:
                return run.compute(7, '0x' + '33' * 32, **hooks), printed.getvalue()
            except BaseException as error:
                error.printed = printed.getvalue()
                raise

    def test_observe_sees_every_step_and_the_result_is_returned(self):
        run = self.run_with(self.computer('''
            for step in ('started', 'progress', 'result', 'done'):
                print(json.dumps(dict(step=step, commitment='0xab' if step == 'result' else None)), flush=True)
        '''))
        seen = []
        result, printed = self.compute(run, observe=seen.append)
        self.assertEqual([step['step'] for step in seen], ['started', 'progress', 'result', 'done'])
        self.assertEqual(result['commitment'], '0xab')
        said = [json.loads(line) for line in printed.splitlines()]
        self.assertEqual([line['step'] for line in said], ['started', 'progress', 'result', 'compute_path_timing'])
        self.assertEqual((said[-1]['native_status'], said[-1]['result_received']), (0, True))

    def test_check_keeps_running_while_the_computing_program_prints_nothing(self):
        run = self.run_with(self.computer('''
            time.sleep(0.6)
            print(json.dumps(dict(step='result', commitment='0xcd')), flush=True)
        '''), poll_seconds=0.05)
        calls = []
        result, printed = self.compute(run, check=lambda: calls.append(time.monotonic()))
        self.assertEqual(result['commitment'], '0xcd')
        self.assertGreaterEqual(len(calls), 5)
        timing = json.loads(printed.splitlines()[-1])
        self.assertEqual((timing['step'], timing['guard_check_calls']), ('compute_path_timing', len(calls)))

    def test_a_failing_check_ends_the_computing_program_and_is_raised(self):
        pid_file = self.dir / 'pid'
        run = self.run_with(self.computer(f'''
            import os
            open({str(pid_file)!r}, 'w').write(str(os.getpid()))
            print(json.dumps(dict(step='started')), flush=True)
            time.sleep(60)
        '''), poll_seconds=0.05)

        class ChainMoved(Exception):
            pass

        def check():
            if pid_file.exists():
                raise ChainMoved
        with self.assertRaises(ChainMoved):
            self.compute(run, check=check)
        pid = int(pid_file.read_text())
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)

    def test_without_hooks_a_failed_computation_still_ends_the_run(self):
        run = self.run_with(self.computer('''
            print(json.dumps(dict(step='failed', code='broken')), flush=True)
            sys.exit(3)
        '''))
        with self.assertRaises(SystemExit) as ended:
            self.compute(run)
        self.assertEqual(ended.exception.code, 3)


class IndependentComparisonTests(unittest.TestCase):
    def test_an_independent_comparison_has_the_same_policy_and_opens_no_transport_again(self):
        settings = load_chain_settings(CHAINS / 'local.json')
        opened = []

        def transport(url):
            rpc = chain_endpoint(settings.chain_id)
            opened.append((url, rpc))
            return rpc
        comparison = EndpointComparison(settings, transport=transport, clock=lambda: 5.0)
        separate = comparison.independent()
        self.assertIsNot(separate, comparison)
        self.assertIs(separate.settings, settings)
        self.assertEqual(separate.label, comparison.label)
        self.assertEqual(len(opened), len(settings.endpoints))      # no transport is opened again


if __name__ == '__main__':
    unittest.main()

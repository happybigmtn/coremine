"""The shared chain view, through a local-chain script that replaces blocks on a disposable Anvil.

Expected values are literals or are read from the node by the test itself, never taken back
from the component under test.
"""
import unittest

from perp_services.chain_view import ChainView, ChainViewError, ConfirmationDepthRequired
from scripts.perp_replace_blocks import LocalChain


class StartTest(unittest.TestCase):
    def test_a_local_chain_gets_depth_one_without_configuration(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc)
            self.assertEqual(view.chain_id, 31337)
            self.assertEqual(view.confirmation_depth, 1)

    def test_a_chain_number_that_is_not_local_refuses_to_start_without_a_depth(self):
        with LocalChain(chain_id=998) as chain:
            with self.assertRaises(ConfirmationDepthRequired):
                ChainView(chain.rpc)
            self.assertEqual(ChainView(chain.rpc, confirmation_depth=4).confirmation_depth, 4)


RECIPIENT = '0x000000000000000000000000000000000000be03'


class ConfirmationsTest(unittest.TestCase):
    def test_confirmations_count_from_the_including_block_and_the_depth_is_reached_exactly_at_the_setting(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc, confirmation_depth=3)
            chain.mine(2)
            sent, height = chain.transfer(RECIPIENT, 7)
            self.assertEqual(height, 3)
            seen = []
            for _ in range(4):
                status = view.transaction(sent)
                seen.append((status.tip.number, status.confirmations, status.depth_reached))
                chain.mine()
            # tip - h + 1 with h = 3
            self.assertEqual(seen, [(3, 1, False), (4, 2, False), (5, 3, True), (6, 4, True)])
            self.assertEqual((status.block.number, status.block.hash), (3, chain.block_hash(3)))
            self.assertEqual(status.confirmation_depth, 3)

    def test_on_a_local_chain_the_depth_is_reached_at_first_inclusion(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc)
            sent, _ = chain.transfer(RECIPIENT, 7)
            status = view.transaction(sent)
            self.assertEqual((status.confirmations, status.depth_reached), (1, True))

    def test_a_transaction_the_chain_does_not_hold_has_no_confirmations(self):
        with LocalChain() as chain:
            status = ChainView(chain.rpc).transaction('0x' + '11' * 32)
            self.assertEqual((status.block, status.confirmations, status.depth_reached), (None, 0, False))


class ReplacedBlocksTest(unittest.TestCase):
    def test_two_replaced_blocks_are_reported_with_the_last_shared_block_and_the_replaced_hashes(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc)
            chain.mine()
            sent, height = chain.transfer(RECIPIENT, 7)
            chain.mine()
            self.assertEqual((height, chain.height()), (2, 3))
            self.assertEqual(view.refresh().number, 3)
            self.assertEqual(view.replacements, ())
            shared, dropped = chain.block_hash(1), [chain.block_hash(2), chain.block_hash(3)]
            before = view.read([('eth_getBalance', [RECIPIENT])])
            self.assertEqual((before.block.hash, before.values), (dropped[1], ('0x7',)))

            chain.replace_blocks(2)  # the transfer is not in the surviving history
            surviving = [chain.block_hash(2), chain.block_hash(3)]
            self.assertNotEqual(surviving, dropped)

            after = view.read([('eth_getBalance', [RECIPIENT])])
            self.assertEqual((after.block.number, after.block.hash, after.values), (3, surviving[1], ('0x0',)))
            status = view.transaction(sent)
            self.assertEqual((status.block, status.confirmations, status.depth_reached), (None, 0, False))

            tip = view.refresh()
            self.assertEqual((tip.number, tip.hash), (3, surviving[1]))
            self.assertEqual(len(view.replacements), 1)
            notice = view.replacements[0]
            self.assertEqual((notice.last_shared.number, notice.last_shared.hash), (1, shared))
            self.assertEqual([(block.number, block.hash) for block in notice.replaced],
                             [(2, dropped[0]), (3, dropped[1])])
            self.assertEqual(notice.depth, 2)
            # a second look at the same chain reports nothing new
            view.refresh()
            self.assertEqual(len(view.replacements), 1)

    def test_blocks_the_view_followed_between_two_looks_are_named_when_replaced(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc)
            chain.mine(3)
            view.refresh()  # the view never looked at blocks 1 and 2 on their own
            shared, dropped = chain.block_hash(1), [chain.block_hash(2), chain.block_hash(3)]
            chain.replace_blocks(2)
            chain.mine()
            view.refresh()
            notice = view.replacements[0]
            self.assertEqual((notice.last_shared.number, notice.last_shared.hash), (1, shared))
            self.assertEqual([block.hash for block in notice.replaced], dropped)

    def test_a_replacement_below_every_block_the_view_reported_names_no_shared_block(self):
        with LocalChain() as chain:
            chain.mine(3)
            view = ChainView(chain.rpc)  # starts at block 3 and has reported nothing below it
            dropped = chain.block_hash(3)
            chain.replace_blocks(2)
            view.refresh()
            notice = view.replacements[0]
            self.assertIsNone(notice.last_shared)
            self.assertEqual([(block.number, block.hash) for block in notice.replaced], [(3, dropped)])

    def test_a_chain_that_only_grows_reports_no_replacement(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc)
            for _ in range(3):
                chain.mine(2)
                view.refresh()
            self.assertEqual((view.tip.number, view.replacements), (6, ()))


BALANCE = ('eth_getBalance', [RECIPIENT])
# Creation code that returns the number of the block it runs in: NUMBER, MSTORE at 0, RETURN 32 bytes.
EXECUTING_BLOCK = ('eth_call', [{'data': '0x4360005260206000f3'}])
STATE_READS = ('eth_getBalance', 'eth_call')


def word(number):
    return '0x' + number.to_bytes(32, 'big').hex()


class PinnedReadsTest(unittest.TestCase):
    def test_a_group_of_reads_comes_from_one_block_while_the_chain_moves_on(self):
        with LocalChain() as chain:
            chain.mine()
            chain.transfer(RECIPIENT, 7)

            def moving(method, params):
                if method in STATE_READS:
                    chain.mine()  # a new block arrives before every read of state
                return chain.rpc(method, params)
            view = ChainView(moving)
            answer = view.read([BALANCE, EXECUTING_BLOCK, BALANCE, EXECUTING_BLOCK])
            self.assertEqual((answer.block.number, answer.block.hash), (2, chain.block_hash(2)))
            self.assertEqual(answer.values, ('0x7', word(2), '0x7', word(2)))
            self.assertGreater(chain.height(), 5)

    def test_reads_at_named_heights_return_the_state_of_those_blocks(self):
        with LocalChain() as chain:
            view = ChainView(chain.rpc, confirmation_depth=2)
            chain.mine()
            chain.transfer(RECIPIENT, 7)
            chain.transfer(RECIPIENT, 5)
            self.assertEqual(chain.height(), 3)
            self.assertEqual(view.historical_reads, 'not_shown')
            seen = []
            for height in (1, 2, 3, None):
                answer = view.read([BALANCE, EXECUTING_BLOCK], block=height)
                self.assertEqual(answer.block.hash, chain.block_hash(answer.block.number))
                self.assertEqual(answer.requested, answer.block)
                seen.append((answer.block.number, answer.values, answer.confirmations, answer.depth_reached))
            self.assertEqual(seen, [(1, ('0x0', word(1)), 3, True), (2, ('0x7', word(2)), 2, True),
                                    (3, ('0xc', word(3)), 1, False), (3, ('0xc', word(3)), 1, False)])
            self.assertEqual(view.historical_reads, 'served')

    def test_only_reads_that_take_a_block_can_be_pinned(self):
        with LocalChain() as chain:
            with self.assertRaises(ValueError):
                ChainView(chain.rpc).read([('eth_blockNumber', [])])


def latest_only(rpc):
    """An endpoint that ignores the block a read of state names and answers from the latest one."""
    def ignoring(method, params):
        return rpc(method, params[:-1] + ['latest'] if method in STATE_READS else params)
    return ignoring


class EndpointThatIgnoresOlderBlocksTest(unittest.TestCase):
    def test_the_view_notes_it_and_names_the_block_the_answer_really_came_from(self):
        with LocalChain() as chain:
            view = ChainView(latest_only(chain.rpc))
            chain.mine()
            chain.transfer(RECIPIENT, 7)
            chain.transfer(RECIPIENT, 5)
            self.assertEqual(chain.height(), 3)
            answer = view.read([BALANCE, EXECUTING_BLOCK], block=1)
            self.assertEqual(view.historical_reads, 'ignored')
            self.assertEqual((answer.requested.number, answer.requested.hash), (1, chain.block_hash(1)))
            self.assertEqual((answer.block.number, answer.block.hash), (3, chain.block_hash(3)))
            self.assertEqual(answer.values, ('0xc', word(3)))
            self.assertEqual(answer.confirmations, 1)

    def test_reads_of_the_latest_block_show_nothing_about_older_ones(self):
        with LocalChain() as chain:
            view = ChainView(latest_only(chain.rpc))
            chain.mine(2)
            answer = view.read([BALANCE])
            self.assertEqual((answer.block.number, answer.requested, view.historical_reads),
                             (2, answer.block, 'not_shown'))

    def test_a_group_such_an_endpoint_answered_from_several_blocks_is_refused(self):
        with LocalChain() as chain:
            def moving(method, params):
                if method in STATE_READS:
                    chain.mine()
                return chain.rpc(method, params)
            view = ChainView(latest_only(moving))
            with self.assertRaises(ChainViewError):
                view.read([BALANCE, BALANCE])


if __name__ == '__main__':
    unittest.main()

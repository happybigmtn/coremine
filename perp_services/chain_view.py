"""One shared view of a chain endpoint for the PERP services.

The confirmation depth is an operating setting of the services. It is not a rule of any
contract and establishes no finality (docs/specs/perp-exchange.md, Implementation Decisions 10).
This module only reads: it sends no transaction and holds no key.
"""
from dataclasses import dataclass
import json
from urllib.request import ProxyHandler, Request, build_opener

LOCAL_CHAIN_IDS = frozenset({31337})
LOCAL_CONFIRMATION_DEPTH = 1
FOLLOWED_BLOCKS = 256  # how many of the latest heights the view remembers the hashes of
ATTEMPTS = 3
# Reads of state whose last parameter names the block; the view supplies that parameter itself.
PINNED_METHODS = frozenset({'eth_call', 'eth_getBalance', 'eth_getCode', 'eth_getStorageAt',
                            'eth_getTransactionCount'})
# Creation code that returns the number of the block it is executed in (NUMBER, MSTORE, RETURN 32
# bytes). Run beside a group of reads, it shows which block the endpoint really answered from.
EXECUTING_BLOCK = {'data': '0x4360005260206000f3'}


class ChainViewError(Exception):
    pass


class RpcError(ChainViewError):
    """The endpoint answered a request with an error."""


class ConfirmationDepthRequired(ChainViewError):
    """A public network has no default confirmation depth; the view does not start without one."""


@dataclass(frozen=True)
class BlockRef:
    number: int
    hash: str


@dataclass(frozen=True)
class TransactionStatus:
    """Where a transaction stands against the confirmation depth, as of `tip`."""
    transaction_hash: str
    block: BlockRef | None  # the block that includes it in the history the endpoint serves, if any
    tip: BlockRef
    confirmations: int  # tip - h + 1 for a transaction included at height h; 0 if not included
    confirmation_depth: int
    depth_reached: bool


@dataclass(frozen=True)
class Replacement:
    """Blocks the view had reported are no longer in the history the endpoint serves."""
    last_shared: BlockRef | None  # None when the replacement goes deeper than the blocks the view remembers
    replaced: tuple  # the BlockRefs that were dropped, lowest first
    depth: int  # heights from the lowest replaced block to the highest one the view had reported
    tip: BlockRef  # latest block of the surviving history when the replacement was noticed


@dataclass(frozen=True)
class PinnedRead:
    """The answers to one group of reads and the one block they all come from."""
    requested: BlockRef
    block: BlockRef  # the block the values were read at
    block_shown: bool  # False when the endpoint could not be made to show which block it executed
    values: tuple
    tip: BlockRef
    confirmations: int  # of `block`, as of `tip`
    confirmation_depth: int
    depth_reached: bool


def http_rpc(url, *, timeout=10):
    """A JSON-RPC transport: `rpc(method, params)` returns the result or raises RpcError."""
    opener = build_opener(ProxyHandler({}))

    def rpc(method, params):
        body = json.dumps(dict(jsonrpc='2.0', id=1, method=method, params=params)).encode()
        request = Request(url, body, {'Content-Type': 'application/json'})
        with opener.open(request, timeout=timeout) as response:
            answer = json.loads(response.read())
        if type(answer) is not dict or 'error' in answer or 'result' not in answer:
            raise RpcError(answer.get('error') if type(answer) is dict else answer)
        return answer['result']
    return rpc


class ChainView:
    def __init__(self, rpc, *, confirmation_depth=None):
        self._rpc = rpc
        self.chain_id = int(rpc('eth_chainId', []), 16)
        if confirmation_depth is None:
            if self.chain_id not in LOCAL_CHAIN_IDS:
                raise ConfirmationDepthRequired(
                    f'chain {self.chain_id} is not a local chain: a confirmation depth must be configured')
            confirmation_depth = LOCAL_CONFIRMATION_DEPTH
        if type(confirmation_depth) is not int or confirmation_depth < 1:
            raise ValueError('The confirmation depth is a whole number of blocks, at least 1')
        self.confirmation_depth = confirmation_depth
        self.tip = None
        self.replacements = ()
        # 'served' only once the endpoint has shown that it answers from an older block when asked;
        # 'ignored' once it has answered a read of another block from the latest one. Until 'served',
        # a service says that it serves only the latest block.
        self.historical_reads = 'not_shown'
        self._followed = {}  # height -> hash of every block reported so far, latest FOLLOWED_BLOCKS heights
        self.refresh()

    def _header(self, tag):
        header = self._rpc('eth_getBlockByNumber', [tag if type(tag) is str else hex(tag), False])
        if header is None:
            return None, None
        return BlockRef(int(header['number'], 16), header['hash']), header['parentHash']

    def _block(self, tag):
        return self._header(tag)[0]

    def refresh(self):
        """Follow the endpoint to its latest block and return it.

        A block reported earlier that the endpoint no longer serves under the same hash adds a
        Replacement to `replacements`; from then on the view follows the surviving history.
        """
        for _ in range(ATTEMPTS):
            if self._follow():
                return self.tip
        raise ChainViewError('The endpoint changed its history while it was being followed')

    def _follow(self):
        tip, parent = self._header('latest')
        followed, replaced, shared = self._followed, [], None
        for number in sorted(followed, reverse=True):
            current = tip if number == tip.number else None if number > tip.number else self._block(number)
            if current is not None and current.hash == followed[number]:
                shared = current
                break
            replaced.append(BlockRef(number, followed[number]))
        if replaced:
            for block in replaced:
                del followed[block.number]
            self.replacements += (Replacement(shared, tuple(reversed(replaced)),
                                              replaced[0].number - replaced[-1].number + 1, tip),)
        # Record every height up to the tip, each one checked against the hash of the one below it.
        first = max(followed) + 1 if followed else tip.number
        for number in range(max(first, tip.number - FOLLOWED_BLOCKS + 1), tip.number + 1):
            block, below = (tip, parent) if number == tip.number else self._header(number)
            if block is None or followed.get(number - 1, below) != below:
                return False  # history changed between two requests: look again from the top
            followed[number] = block.hash
        for number in [number for number in followed if number <= tip.number - FOLLOWED_BLOCKS]:
            del followed[number]
        self.tip = tip
        return True

    def transaction(self, transaction_hash):
        tip = self.refresh()
        receipt = self._rpc('eth_getTransactionReceipt', [transaction_hash])
        block = None
        if receipt is not None:
            block = BlockRef(int(receipt['blockNumber'], 16), receipt['blockHash'])
            if block.number > tip.number:
                tip = self.refresh()
            if self._block(block.number) != block:
                block = None  # the receipt names a block that is no longer in the served history
        confirmations = 0 if block is None else tip.number - block.number + 1
        return TransactionStatus(transaction_hash, block, tip, confirmations, self.confirmation_depth,
                                 confirmations >= self.confirmation_depth)

    def _executing(self, pin):
        try:
            answer = self._rpc('eth_call', [EXECUTING_BLOCK, pin])
            return int(answer, 16) if len(answer) == 66 else None
        except (RpcError, TypeError, ValueError):
            return None

    def read(self, reads, block=None):
        """Answer a group of `(method, params)` reads from one block: the latest, or the height `block`.

        `params` leave out the block; the view adds it, so no member of the group can name another.
        """
        reads = [(method, list(params)) for method, params in reads]
        if not reads or any(method not in PINNED_METHODS for method, _ in reads):
            raise ValueError('Only reads of state that take a block can be pinned to one')
        for _ in range(ATTEMPTS):
            tip = self.refresh()
            requested = tip if block is None else self._block(block) if block <= tip.number else None
            if requested is None:
                raise ValueError(f'Block {block} is not in the history the endpoint serves')
            pin = {'blockHash': requested.hash}
            try:
                before = self._executing(pin)
                values = tuple(self._rpc(method, params + [pin]) for method, params in reads)
                after = self._executing(pin)
            except RpcError:
                if self._block(requested.number) == requested:
                    raise
                continue  # the pinned block was replaced during the group: look again
            if before != after:
                continue
            source = requested
            if before is not None and before != requested.number:
                # Every probe ran in one other block: the endpoint ignored the block it was asked for.
                self.historical_reads = 'ignored'
                tip = self.refresh()
                source = self._block(before) if before <= tip.number else None
                if source is None or self._executing(pin) != before:
                    continue
            elif before is not None and requested.number < tip.number:
                self.historical_reads = 'served'
            for reported in {requested, source}:
                if reported.number > tip.number - FOLLOWED_BLOCKS:
                    self._followed.setdefault(reported.number, reported.hash)
            confirmations = tip.number - source.number + 1
            return PinnedRead(requested, source, before is not None, values, tip, confirmations,
                              self.confirmation_depth, confirmations >= self.confirmation_depth)
        raise ChainViewError('The reads could not be answered from one block')

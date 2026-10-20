"""What a client believes about the chain: values compared across the endpoints the user chose.

An endpoint decides what a client sees, and a dishonest one can return a true block hash beside a
false balance or price (docs/specs/prrp/interfaces.md, section 1.1; decentralized-operation.md,
section 6.1). With two or more endpoints every requested value is read from each at the same block
number and returned only if the block hashes, the block timestamps and every value are equal;
otherwise nothing is returned and the refusal is `endpoints_disagree`. With one endpoint every
answer is labelled unverified. Agreement detects a disagreement; it proves nothing when every
endpoint is wrong.

Everything about the chain comes from its settings file (`perp_services/chain_settings.py`), and
every endpoint is reached through the shared chain view. This module only reads: it sends no
transaction and holds no key.
"""
from dataclasses import dataclass
import time

from perp_services.chain_view import BlockRef, ChainView, ChainViewError, http_rpc

COMPARED, UNVERIFIED = 'compared', 'unverified'


class ComparisonError(Exception):
    pass


class WrongChain(ComparisonError):
    """An endpoint reports another chain number than the settings file names; nothing is started."""


class UnsupportedSettledRule(ComparisonError):
    """The settings file names a rule for "settled" that this comparison does not implement."""


class NotSettled(ComparisonError):
    """A read for accounting named a block that is not settled on every endpoint."""


class Refusal(ComparisonError):
    """Nothing is returned, so nothing can be signed or released; `code` is the stable refusal code."""
    code = None


class EndpointsDisagree(Refusal):
    code = 'endpoints_disagree'


class StaleInput(Refusal):
    code = 'stale_input'


class EndpointNotTrusted(Refusal):
    """The only endpoint is not marked as trusted in the settings file."""
    code = 'endpoint_not_trusted'


@dataclass(frozen=True)
class ComparedRead:
    """The answers to one group of reads, from one block, as every endpoint gave them."""
    values: tuple
    block_number: int
    block_hash: str
    block_timestamp: int
    settled: bool  # by the rule of the settings file, on every endpoint
    label: str  # 'compared' with two or more endpoints, 'unverified' with one
    endpoints: int


@dataclass(frozen=True)
class BoundaryReport:
    """What one endpoint showed of the boundary block: the block at that height as it serves it, and the block
    that makes it settled there by the settings file's rule: its latest block under a count of blocks, the block
    its tag names under a chain tag. Read from the endpoint; nothing here is computed from the rule."""
    number: int
    hash: str
    timestamp: int
    certified: BlockRef


@dataclass(frozen=True)
class DeadlineAnswer:
    """Whether a settled block at or after a deadline exists, the settled block that was compared, and what
    each endpoint showed of it: the proof boundary a miner hands to its computing program as it is."""
    passed: bool
    block_number: int | None  # None while no block is settled
    block_hash: str | None
    block_timestamp: int | None
    label: str
    endpoints: int
    settled_rule: str | None = None
    settled_tag: str | None = None
    reports: tuple = ()  # a BoundaryReport for each configured endpoint, in configuration order; () while none


@dataclass(frozen=True)
class _Endpoint:
    url: str
    rpc: object
    view: ChainView


class EndpointComparison:
    def __init__(self, settings, *, transport=http_rpc, clock=time.time):
        """Start a view of every endpoint of `settings`; `transport(url)` gives the JSON-RPC transport of one."""
        if settings.settled.rule not in ('block_count', 'chain_tag'):
            raise UnsupportedSettledRule(f'the rule {settings.settled.rule!r} for a settled block is not implemented')
        self.settings = settings
        self._clock = clock
        self._depth = settings.settled.blocks
        self._endpoints = []
        for endpoint in settings.endpoints:
            rpc = transport(endpoint.url)
            chain_id = int(rpc('eth_chainId', []), 16)
            if chain_id != settings.chain_id:
                raise WrongChain(f'{endpoint.url} reports chain {chain_id}; '
                                 f'the settings file is for chain {settings.chain_id}')
            view = ChainView(rpc, settings=settings)
            self._endpoints.append(_Endpoint(endpoint.url, rpc, view))
        self.label = COMPARED if len(self._endpoints) > 1 else UNVERIFIED
        self._trusted = len(self._endpoints) > 1 or settings.endpoints[0].trusted

    def independent(self):
        """Start separate mutable views with the same policy and guarded transports."""
        transports = {endpoint.url: endpoint.rpc for endpoint in self._endpoints}
        return EndpointComparison(self.settings, transport=transports.__getitem__, clock=self._clock)

    def latest(self, reads):
        """Answer `(method, params)` reads from the latest block every endpoint has. Not for signing."""
        return self._read(reads, self._latest())[0]

    def at_block(self, reads, *, block):
        """Continue a read at its named block, comparing every endpoint; never a signing freshness check."""
        if type(block) is not int or block < 0:
            raise ValueError('a block number is a nonnegative integer')
        return self._read(reads, block)[0]

    def signing_inputs(self, reads):
        """Answer reads a signature will depend on, from the latest block, or refuse.

        Refused with one endpoint that is not marked as trusted, when the endpoints disagree, and
        when the block is older, by the client's own clock, than the limit of the settings file.
        """
        self._require_trust()
        read = self.latest(reads)
        age, limit = self._clock() - read.block_timestamp, self.settings.signing_block_max_age_seconds
        if age > limit:
            raise StaleInput(f'block {read.block_number} is {age:.0f} seconds old by this clock; the limit is {limit}')
        return read

    def accounting(self, reads, block=None):
        """Answer reads from a settled block: the height `block`, or the latest settled one.

        For reports, the resolution of a request and the release of reservations. Never refused
        for age, and never to be used for a price, a quote or a deadline.
        """
        bounds = self._settled() if block is None else None
        number = min(bounds) if bounds is not None else block
        if number < 0:
            raise NotSettled('no block is settled yet')
        read, settled = self._read(reads, number)
        if not settled:
            raise NotSettled(f'block {number} is not settled on every endpoint')
        return read

    def settled_through(self):
        """The highest block settled on every endpoint by the settings file's rule, a count of blocks or a chain
        tag; -1 while no block is settled on every endpoint. For accounting only."""
        return min(self._settled())

    def deadline_passed(self, deadline):
        """Whether a settled block with a timestamp at or after `deadline` exists on every endpoint.

        The question a miner asks before it releases a result. Yes only when every endpoint gives
        the same number, hash and timestamp for such a block. An endpoint that shows a settled
        block at or after the deadline which another does not yet show settled is a disagreement:
        the caller releases nothing and asks again at the next block.
        """
        self._require_trust()
        settled = [-1 if bound is None else bound.number for bound, _ in self._certified_bounds()]
        number = min(settled)
        if number < 0:
            return DeadlineAnswer(False, None, None, None, self.label, len(self._endpoints),
                                  self.settings.settled.rule, self.settings.settled.tag)
        shown = {self._numbered(endpoint, number) for endpoint in self._endpoints}
        if len(shown) > 1:
            raise EndpointsDisagree(f'the endpoints differ on settled block {number}')
        (_, block_hash, timestamp), = shown
        if timestamp < deadline:
            for endpoint, own in zip(self._endpoints, settled):
                if own > number and self._numbered(endpoint, own)[-1] >= deadline:
                    raise EndpointsDisagree(f'{endpoint.url} shows settled block {own} at or after the deadline; '
                                            f'another endpoint has settled only up to block {number}')
        # A fork or a regressing tag between the first certification and the boundary read must
        # not pair old certification with a newly served boundary. Certify again, then compare
        # that same boundary on each current history before releasing it to the caller.
        reports = []
        for endpoint, (bound, certified) in zip(self._endpoints, self._certified_bounds()):
            shown = self._numbered(endpoint, number)
            if bound is None or bound.number < number or shown != (number, block_hash, timestamp):
                raise EndpointsDisagree(f'{endpoint.url} changed its certified history during the boundary read')
            reports.append(BoundaryReport(*shown, certified))
        return DeadlineAnswer(timestamp >= deadline, number, block_hash, timestamp, self.label,
                              len(self._endpoints), self.settings.settled.rule, self.settings.settled.tag,
                              tuple(reports))

    def _require_trust(self):
        if not self._trusted:
            raise EndpointNotTrusted('one endpoint is configured and the settings file does not mark it as trusted')

    def _settled(self):
        return [-1 if block is None else block.number for block, _ in self._certified_bounds()]

    def _certified_bounds(self):
        """For each endpoint, (the last block it settles by the settings file's rule, the block that certifies
        it: the endpoint's latest under a count of blocks, the tag's block under a chain tag); (None, None) while
        it settles none. The one place a settled block is decided."""
        bounds = []
        for endpoint in self._endpoints:
            block = endpoint.view.settled_block()
            if block is not None and self._numbered(endpoint, block.number)[:2] != (block.number, block.hash):
                raise EndpointsDisagree(f'{endpoint.url} changed its settled block during the comparison')
            certified = None if block is None else endpoint.view.tip if endpoint.view.settled_tag is None else block
            bounds.append((block, certified))
        return tuple(bounds)

    def _latest(self):
        return min(endpoint.view.refresh().number for endpoint in self._endpoints)

    def _numbered(self, endpoint, number):
        """`(number, hash, timestamp)` of the block the endpoint serves at height `number`."""
        header = endpoint.rpc('eth_getBlockByNumber', [hex(number), False])
        if header is None:
            raise ChainViewError(f'{endpoint.url} does not serve block {number}')
        return int(header['number'], 16), header['hash'], int(header['timestamp'], 16)

    def _read(self, reads, number):
        """The reads at height `number` from every endpoint, and whether that block is settled on each."""
        reads = [(method, list(params)) for method, params in reads]
        answers, settled = [], True
        for endpoint in self._endpoints:
            pinned = endpoint.view.read(reads, block=number)
            header = endpoint.rpc('eth_getBlockByHash', [pinned.block.hash, False])
            if header is None or header['hash'] != pinned.block.hash:
                raise ChainViewError(f'{endpoint.url} no longer serves the block it answered from')
            answers.append((pinned.block.number, pinned.block.hash, int(header['timestamp'], 16), pinned.values))
            settled = settled and pinned.depth_reached
        differing = [part for part, shown in zip(('block number', 'block hash', 'block timestamp'), zip(*answers))
                     if len(set(shown)) > 1]
        differing += [f'read {index + 1} ({method})' for index, (method, _) in enumerate(reads)
                      if len({values[index] for *_, values in answers}) > 1]
        if differing:
            raise EndpointsDisagree(f'the endpoints differ at block {number} on: ' + ', '.join(differing))
        block_number, block_hash, timestamp, values = answers[0]
        return ComparedRead(values, block_number, block_hash, timestamp, settled, self.label,
                            len(self._endpoints)), settled

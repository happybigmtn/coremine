"""The one sender of the EVM programs' transactions: what limit, what price, which nonce, what a refusal means,
when a transaction is "sent, outcome unknown", and what sending one would cost at most.

`perp_miner/mine_epoch.py`, `perp_miner/keep_mining.py`, `perp_miner/mine_through_aggregator.py` and
`perp_services/aggregator.py` send through a `Sender`; a check made before anything is signed (a preflight, or
"can the sending address pay to record this itself?") asks the same `Sender`, so it cannot disagree with the send.

- **Gas limit.** The node's estimate, asked from the sending address on the pending state, with a quarter of it
  more and at least 200,000 more, never above the largest kind of block of the settings file (a limit above it
  is never included) nor below the estimate. One policy for every program, chosen over the two it replaces
  (twice the estimate and 200,000 for the miners, a quarter and 100,000 for the aggregator): the margin of a
  small call stays at least what the miners gave it, and a large list of commitments is not given a whole
  block, which would wait for an empty one and need twice the funds. A call whose estimate is known to come out
  too low (a `mine` call, whose skipped items do not fail it) is given its own counted limit by its caller.
- **Price.** A `Pricing`: the first bid is the price the node reports times `first_multiple`, never above the
  highest bid, which is the user's highest price or the reported price times `highest_multiple`. A one-shot
  sender (`ONE_SHOT`) bids twice the reported price and never replaces; a replacing one (`keep_mining.py`) starts
  at the reported price and rises to the highest on its own schedule.
- **Nonce.** The lowest the node does not count as used, pending included, that no transaction the caller still
  holds has: a nonce a dropped transaction gave back is taken again.
- **Refusal.** A node that refuses the estimate refuses the call: `NotSent` with the mine's code for the reason's
  selector (`refused_in_simulation` for one the table does not name). A node that does not answer is
  `unavailable`. Either way nothing was sent.
- **Sent, outcome unknown.** From the moment the signed bytes are handed to an endpoint the answer is never
  "nothing sent": when no endpoint took it and at least one did not answer, it is held under the hash computed
  here, which is how it is then looked for.

It reads the chain only through the endpoints it is given and holds only the sending key it is given.
"""
from dataclasses import dataclass
import time

from perp_services.chain_view import RpcError

GAS_HEADROOM_DIVISOR, LEAST_GAS_HEADROOM = 4, 200_000


def as_hex(data):
    return data if type(data) is str else '0x' + bytes(data).hex()


class NotSent(Exception):
    """Nothing was sent. `code` is the stable code (interfaces.md, section 4); `simulated` is True when the node
    refused the call in simulation, with `reason` the first four bytes of its revert data."""

    def __init__(self, code, detail, *, simulated=False, reason=None):
        super().__init__(detail)
        self.code, self.simulated, self.reason = code, simulated, reason


@dataclass(frozen=True)
class Pricing:
    first_multiple: int = 2
    highest_multiple: int = 2
    highest: int | None = None      # the user's highest price; replaces highest_multiple times the price seen

    def bids(self, seen):
        highest = self.highest or self.highest_multiple * seen
        return min(highest, self.first_multiple * seen), highest


ONE_SHOT = Pricing()


@dataclass(frozen=True)
class Handed:
    """A transaction an endpoint holds, or may hold: `answered` is False when none answered the hand-over, and
    `transaction` is then the hash computed here; `problems` are what the endpoints before it said."""
    transaction: str
    answered: bool
    problems: tuple = ()


@dataclass(frozen=True)
class Sent:
    transaction: str
    receipt: dict | None

    @property
    def sent(self):
        return 'sent_known' if self.receipt is not None else 'sent_unknown'


class Sender:
    def __init__(self, account, settings, rpcs, *, refusals, pricing=ONE_SHOT):
        """`account` signs, `settings` gives the chain number and the kinds of block, `rpcs` are the endpoints'
        transports (the first one is asked for estimates, prices, nonces and receipts), and `refusals` maps a
        revert selector to the mine's code."""
        self.account, self.chain_id, self.rpcs = account, settings.chain_id, list(rpcs)
        self.largest_block = max(kind.gas_limit for kind in settings.block_kinds)
        self.refusals, self.pricing = refusals, pricing

    # ------------------------------------------------------------------ what a transaction would be

    def limit_for(self, estimate):
        """The gas limit given to a call the node estimated at `estimate`."""
        headroom = max(estimate // GAS_HEADROOM_DIVISOR, LEAST_GAS_HEADROOM)
        return max(estimate, min(estimate + headroom, self.largest_block))

    def gas_limit(self, to, data):
        """The gas limit of a call of `to` with `data`, from the node's estimate; `NotSent` when it would refuse."""
        estimate = self._ask('eth_estimateGas', [{'from': self.account.address, 'to': to, 'data': as_hex(data)},
                                                 'pending'], simulated=True)
        return self.limit_for(int(estimate, 16))

    def gas_price(self):
        """The price the node reports now."""
        return int(self._ask('eth_gasPrice', []), 16)

    def bids(self, seen=None):
        """(first bid, highest bid) at the reported price `seen`, asked of the node when not given."""
        return self.pricing.bids(self.gas_price() if seen is None else seen)

    def max_cost(self, gas=None, *, to=None, data=None, seen=None):
        """The most a transaction of `gas` (or of the limit this sender gives the call of `to` with `data`) costs
        in the gas token's smallest unit, at the highest bid."""
        gas = self.gas_limit(to, data) if gas is None else gas
        return gas * self.bids(seen)[1]

    def nonce(self, held=()):
        nonce = int(self._ask('eth_getTransactionCount', [self.account.address, 'pending']), 16)
        while nonce in held:
            nonce += 1
        return nonce

    def balance(self):
        return int(self._ask('eth_getBalance', [self.account.address, 'latest']), 16)

    # ------------------------------------------------------------------ sending

    def hand_over(self, to, data, nonce, gas, price):
        """Sign the transaction and hand it to the first endpoint that takes it. `NotSent` when every endpoint
        answered and refused it; a `Handed` otherwise, with its outcome unknown when none answered."""
        signed = self.account.sign_transaction(dict(to=bytes.fromhex(to[2:]), data=as_hex(data), value=0,
                                                    chainId=self.chain_id, nonce=nonce, gas=gas, gasPrice=price))
        raw, problems, no_answer = as_hex(signed.raw_transaction), [], False
        for endpoint in self.rpcs:
            try:
                return Handed(endpoint('eth_sendRawTransaction', [raw]), True, tuple(problems))
            except RpcError as error:       # the endpoint answered, and refused it
                problems.append(str(error))
            except OSError as error:        # no answer: the endpoint may hold it
                no_answer = True
                problems.append(str(error))
        if no_answer:
            return Handed(as_hex(signed.hash), False, tuple(problems))
        raise NotSent('unavailable', f'no endpoint took the transaction: {problems}')

    def receipt(self, transactions):
        """(receipt, transaction) of the first of `transactions` the chain shows included, or (None, None).
        An endpoint that does not answer raises: that is not "no receipt"."""
        for transaction in transactions:
            receipt = self.rpcs[0]('eth_getTransactionReceipt', [transaction])
            if receipt is not None:
                return receipt, transaction
        return None, None

    def held(self, transactions, nonce=None):
        """Whether an endpoint may still hold one of `transactions`: one that answers counts a waiting
        transaction of the sender at `nonce`, or shows one of them by its hash. An endpoint that does not answer
        (or answers nonsense) is not asked further; when none answers, it is held, since nothing says it is gone.
        One endpoint that keeps failing thus never holds a transaction forever."""
        sender, answered = self.account.address, False
        for endpoint in self.rpcs:
            try:
                if nonce is not None:
                    included = int(endpoint('eth_getTransactionCount', [sender, 'latest']), 16)
                    waiting = int(endpoint('eth_getTransactionCount', [sender, 'pending']), 16)
                    if included <= nonce < waiting:
                        return True
                if any(endpoint('eth_getTransactionByHash', [transaction]) is not None
                       for transaction in transactions):
                    return True
                answered = True
            except (RpcError, OSError, ValueError, TypeError):
                continue
        return not answered

    def send(self, to, data, *, receipt_seconds, until=None, clock=time.time, pause=lambda: time.sleep(1),
             told=None):
        """Send one transaction at the first bid and wait for its receipt: `receipt_seconds`, and then, having
        called `told(transaction)` once, on until `clock()` reaches `until`, after which the transaction is of
        no use. `NotSent` when nothing was sent; otherwise a `Sent`, without a receipt when none came."""
        gas = self.gas_limit(to, data)
        nonce = self.nonce()
        first, _ = self.bids()
        handed = self.hand_over(to, data, nonce, gas, first)
        end, said = clock() + receipt_seconds, False
        while True:
            try:
                receipt, _ = self.receipt([handed.transaction])
            except (RpcError, OSError):
                receipt = None
            if receipt is not None:
                return Sent(handed.transaction, receipt)
            now = clock()
            if now >= end and not said:
                said = True
                if told is not None:
                    told(handed.transaction)
            if now >= max(end, until or 0):
                return Sent(handed.transaction, None)
            pause()

    def _ask(self, method, params, simulated=False):
        try:
            return self.rpcs[0](method, params)
        except RpcError as error:
            if not simulated:
                raise NotSent('unavailable', f'the endpoint refused {method}: {error}') from None
            reason = error.args[0].get('data') if error.args and type(error.args[0]) is dict else None
            reason = reason if type(reason) is str else '0x'
            code = self.refusals.get(bytes.fromhex(reason[2:10]) if len(reason) >= 10 else b'',
                                     'refused_in_simulation')
            raise NotSent(code, f'the call would be refused: {error}'[:300], simulated=True,
                          reason=reason[:10]) from None
        except OSError as error:
            raise NotSent('unavailable', f'no answer to {method}: {type(error).__name__}') from None

#!/usr/bin/env python3
"""The reference miner committing through an aggregator: it mines one epoch without a commitment transaction.

    python -B perp_miner/mine_through_aggregator.py --settings <chain settings file> --mine 0x<mine> \\
        --recipient 0x<address> --sending-key-file <file> --dir <directory for saved values> \\
        --aggregator http://127.0.0.1:<port> [--aggregator ...] [--tip <base units> --recipient-key-file <file>] [--payee 0x<address>]

It is `mine_epoch.py` with one step changed: the commitment is handed to an aggregator, which records it with
many others in one `recordLeaves` (docs/specs/prrp/relayer-and-services.md, section 3). Everything else is the
same program: the same computing program, release rule, reads through the comparison of the user's endpoints
and separate sending key, which here pays for the proof and the collection.

- **What the aggregator is given.** The epoch, the commitment, and a statement of the tip and the payee, which
  it cannot check. Never the work fingerprint or the result: with either it could take the reward.
- **What is believed.** Nothing the aggregator answers. Whether the commitment is recorded is read from the
  chain: the miner looks for it in the `LeavesRecorded` events of the epoch through its own endpoints, takes its
  position from the list, rebuilds its path, and checks both against the root the mine shows recorded. The
  aggregator may be switched off the moment it has posted.
- **A bare root.** An aggregator may record a root with `recordRoot` and keep the leaves to itself. Then no
  event lists the commitment and the path is whatever the aggregator serves. The miner checks it against the
  recorded root all the same and warns that the path exists only where the aggregator keeps it.
- **The fallback cutoff.** If the commitment is not on the chain by the fallback cutoff (five minutes before the
  commitment deadline unless told otherwise), the miner hands it to every other aggregator it was given and,
  if the sending address holds enough of the gas token, records it itself. With no gas it says that it needs
  another relayer or gas, and how much.
- **The tip.** `--tip` is offered out of the reward to `--payee`; without `--payee` a tip above zero names the
  payee the first aggregator that answers publishes, and is refused before computing when none does. The
  default is no tip. An aggregator is paid when a miner
  names it; whether it requires that is in its terms, which the miner reports before it computes. The miner
  never reports that its commitment will be carried: an aggregator may refuse or fail. A positive tip needs
  `--recipient-key-file`, a private file with that recipient's key, to sign the terms before computing.
  The key is kept separate from the sending key and is never sent to an aggregator.

The local chain or a chain with a checked configuration, as `mine_epoch.py`. An aggregator is spoken to on this
machine, or over HTTPS when the chain is one with a checked configuration.
Research code that nobody has reviewed; running it authorizes no deployment and no use of capital.
"""
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))
from mine_epoch import (AGAIN, LOCAL_HOSTS, NOT_UNDER_A_ROOT, ZERO_ADDRESS, Refused, Run, as_hex, options, say,
                        selector)
from eth_abi import decode, encode
from eth_utils import keccak, to_checksum_address
from perp_services.chain_settings import InvalidChainSettings, load_chain_settings
from perp_services.chain_view import RpcError
from perp_services.sending_chains import NotAdmitted, admit, endpoint_allowed

LEAVES_RECORDED = as_hex(keccak(text='LeavesRecorded(uint256,bytes32,bytes32[])'))
ROOT_RECORDED = as_hex(keccak(text='RootRecorded(uint256,bytes32,bytes32)'))
LONGEST_PATH = 24
FALLBACK_CUTOFF_SECONDS = 300      # docs/specs/prrp/relayer-and-services.md, section 9


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """An aggregator that answers with a redirect is not followed anywhere: the answer counts as none."""

    def redirect_request(self, request, fp, code, msg, headers, newurl):
        return None


# The connection goes to the address the URL names and nowhere else: no proxy from the environment
# (http_proxy and the like would send a loopback call to another machine) and no redirect.
DIRECT = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect)
LARGEST_ANSWER = 1 << 20           # bytes of an aggregator's answer that are read


def ask(url, path, body=None):
    """One call to an aggregator; its JSON answer, or a refusal `unavailable` made here when none came."""
    request = urllib.request.Request(url.rstrip('/') + path, data=None if body is None else json.dumps(body).encode(),
                                     headers={'Content-Type': 'application/json'})
    try:
        with DIRECT.open(request, timeout=5) as reply:
            answer = json.loads(reply.read(LARGEST_ANSWER))
    except (OSError, ValueError, urllib.error.URLError) as error:
        return dict(code='unavailable', sent='nothing_sent', detail=f'no answer: {type(error).__name__}')
    return answer if type(answer) is dict else dict(code='unavailable', sent='nothing_sent', detail='not an object')


def rebuilt_path(commitments, position):
    """The path of the commitment at `position` in the tree `recordLeaves` computes (token-and-mining.md,
    section 3.5): leaf i is hash(0x00 ‖ commitment i), the row is extended with 32 zero bytes up to the next
    power of two, and neighbours are paired left to right with hash(0x01 ‖ left ‖ right)."""
    row = [keccak(b'\x00' + commitment) for commitment in commitments]
    width = 1
    while width < len(row):
        width *= 2
    row += [bytes(32)] * (width - len(row))
    path = []
    while len(row) > 1:
        path.append(row[position ^ 1])
        row = [keccak(b'\x01' + left + right) for left, right in zip(row[::2], row[1::2])]
        position >>= 1
    return path


def root_of(commitment, position, path):
    """The root a commitment reaches by its position and path, as the mine reads them."""
    node = keccak(b'\x00' + commitment)
    for level, sibling in enumerate(path):
        node = keccak(b'\x01' + (sibling + node if position >> level & 1 else node + sibling))
    return node


def configured_chain(path):
    """Whether the settings file names a chain with a checked configuration. A file that cannot be read or is not
    admitted is refused by the run itself, with the reason; here it only keeps the aggregator on this machine."""
    try:
        return admit(load_chain_settings(path)) == 'configured'
    except (InvalidChainSettings, NotAdmitted):
        return False


def https_service(url):
    return endpoint_allowed(url) and urlsplit(url).scheme == 'https'


class Relayed(Run):
    def __init__(self, args):
        # Before the key file is read or any connection is opened.
        if args.tip < 0:
            raise Refused('invalid_field', 'a tip is a whole number of token base units', field='tip')
        public = configured_chain(args.settings)
        for url in args.aggregator:
            parts = urlsplit(url)
            if not (parts.scheme == 'http' and parts.hostname in LOCAL_HOSTS or public and https_service(url)):
                raise Refused('not_a_local_chain', f'{url}: this program speaks to an aggregator on this machine, '
                              'or over HTTPS on a chain with a checked configuration, and to no other',
                              field='aggregator')
        super().__init__(args)
        self.tip = args.tip
        self.payee = to_checksum_address(self.address('payee', args.payee)) if args.payee else None
        self.recipient_signer = None
        recipient_key_file = getattr(args, 'recipient_key_file', None)
        if self.tip and recipient_key_file:
            from perp_services.private_keys import ClientError, external_signer
            try:
                self.recipient_signer = external_signer(recipient_key_file)
            except ClientError as error:
                raise Refused('invalid_field', f'the recipient key file cannot be used: {error}',
                              field='recipient-key-file')
        self.aggregators = []          # those that answered with terms for this chain and mine, in the order given

    # ------------------------------------------------------------------ before computing

    def begin(self):
        """Read the terms of every aggregator and say, before anything is computed, which will be used, on what
        terms, and what tip is offered to whom."""
        super().begin()
        # The tip is hashed into the commitment and the mine refuses a proof whose tip is above its maximum, so
        # a tip above it is refused here, before anything is computed for a commitment that cannot be proved.
        most, = self.call('maxTip()', returns=['uint256'])
        if self.tip > most:
            raise Refused('tip_above_maximum', f'the mine takes no tip above {most}; the tip is {self.tip}',
                          field='tip', tip=str(self.tip), max_tip=str(most))
        answers = [(url, ask(url, '/terms')) for url in self.args.aggregator]
        stated = {}
        for url, terms in answers:
            if 'chain_id' not in terms and 'mine' not in terms:
                self.aggregators.append(url)        # it gave no terms now; it is still asked when the time comes
            elif (terms.get('chain_id') == self.settings.chain_id and type(terms.get('mine')) is str
                    and terms['mine'].lower() == self.mine.lower()):
                self.aggregators.append(url)
                stated[url] = terms
                if self.payee is None and self.tip:
                    self.payee = to_checksum_address(self.address('payee', terms.get('payee') or ''))
            # Terms for another chain or another mine are no terms for this run: that aggregator is not used.
        if self.tip and int(self.payee or ZERO_ADDRESS, 16) == 0:
            # The zero address with a tip would pay whoever sends the proof: no aggregator was named or published
            # a payee, so nobody would be paid for carrying the commitment. Refused before anything is computed.
            raise Refused('invalid_field', 'a tip above zero needs a payee: give --payee, or an aggregator that '
                          'publishes one in its terms', field='payee', tip=str(self.tip))
        self.payee = self.payee or ZERO_ADDRESS
        for url, terms in answers:
            say('relayer', kind='aggregator', url=url, used=url in self.aggregators, terms=stated.get(url),
                code=None if url in stated else terms.get('code') if url in self.aggregators else 'invalid_field',
                statement='the terms are the aggregator\'s own statement', tip=str(self.tip), payee=self.payee,
                carried=None, detail='whether the commitment is carried is not known until the chain shows it')

    # ------------------------------------------------------------------ the commitment

    def commit(self, number, identity, result, commit_deadline):
        commitment = result['commitment']
        self.cutoff = cutoff = commit_deadline - self.args.fallback_cutoff_seconds
        holding = self.deliver(number, commitment, self.aggregators)
        fallen_back, needed = False, None
        while True:
            membership = self.on_chain(number, identity, commitment, holding)
            if membership is not None:
                return membership
            now = max(self.latest()['block_timestamp'], int(self.clock()))
            if now >= commit_deadline:
                if self.seed_changed(number, identity, result):
                    return AGAIN
                raise self.needs(number, commitment, needed,
                                 'the commitment deadline passed and the commitment is not on the chain')
            if now >= cutoff or not holding:
                # Another way: every aggregator that does not hold it yet, and its own transaction if the
                # sending address can pay for one.
                needed = self.gas_token_needed(number, commitment) or needed
                pays = needed is not None and self.balance() >= needed
                if not fallen_back:
                    fallen_back = True
                    if self.seed_changed(number, identity, result):
                        return AGAIN
                    others = [url for url in self.aggregators if url not in holding]
                    say('fallback', epoch=number, commitment=commitment, fallback_cutoff_at=cutoff, at=now,
                        reason='not_on_chain_at_the_fallback_cutoff' if holding else 'no_aggregator_took_it',
                        held_by=holding, tries=others, records_directly=pays)
                    holding = holding + self.deliver(number, commitment, others)
                if pays:
                    return super().commit(number, identity, result, commit_deadline)
                # No gas: it says what is needed while there is still time to supply it, and looks again.
                said = dict(self.needs(number, commitment, needed, 'the commitment is not on the chain').fields)
                del said['sent']
                self.waiting(said.pop('code'), 'next_block', said.pop('detail'), **said)
            self.pause()

    def deliver(self, number, commitment, aggregators):
        """Hand the commitment to the first of `aggregators` that takes it, with the declared tip and payee
        and nothing else. Returns the one that accepted it or holds it already, as a list; empty when none did."""
        holding = []
        for url in aggregators:
            answer = ask(url, '/commitments', dict(epoch=number, commitment=commitment, tip=str(self.tip),
                                                   payee=self.payee))
            say('delivered', url=url, epoch=number, commitment=commitment, tip=str(self.tip), payee=self.payee,
                code=answer.get('code', 'unavailable'), sent='nothing_sent',
                **{name: answer[name] for name in ('limit', 'next_posting_at', 'intake_cutoff_at',
                                                   'fallback_cutoff_at', 'detail') if name in answer})
            if answer.get('code') in ('accepted', 'duplicate'):
                return [url]
        return holding

    def balance(self):
        return int(self.rpcs[0]('eth_getBalance', [self.account.address, 'latest']), 16)

    def gas_token_needed(self, number, commitment):
        """What the sending address must hold for `send` to record the commitment itself; None when the mine
        would refuse the recording anyway."""
        data = as_hex(selector('recordCommitment(uint256,bytes32)')
                      + encode(['uint256', 'bytes32'], [number, bytes.fromhex(commitment[2:])]))
        try:
            gas = int(self.rpcs[0]('eth_estimateGas', [{'to': self.mine, 'data': data}, 'latest']), 16)
            return (2 * gas + 200_000) * 2 * int(self.rpcs[0]('eth_gasPrice', []), 16)
        except (RpcError, OSError):
            return None

    def needs(self, number, commitment, needed, detail):
        return Refused('commitment_not_recorded', f'{detail}: another relayer is needed, or gas for the sending '
                       'address to record it itself', epoch=number, commitment=commitment,
                       needs=['another_relayer', 'gas'], gas_token=self.settings.gas_token.symbol,
                       gas_token_needed=None if needed is None else str(needed),
                       gas_token_held=str(self.balance()), sender=self.account.address)

    # ------------------------------------------------------------------ what the chain shows

    def on_chain(self, number, identity, commitment, holding):
        """How a proof names the commitment if the chain shows it recorded, else None. A commitment under a root
        counts only with a position and a path that reach a root the mine shows recorded."""
        word = bytes.fromhex(commitment[2:])
        shown = self.events(number, identity['start_block'])
        if shown is None:
            return None
        leaves, bare_roots = shown
        for root, listed, where in leaves:
            if word in listed:
                position = listed.index(word)
                return self.checked(number, commitment, bytes.fromhex(root[2:]), position,
                                    rebuilt_path(listed, position), 'chain', where)
        recorded, = self.call('commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'], [number, word], ['bool'])
        if recorded:        # somebody recorded it directly
            say('committed', epoch=number, commitment=commitment, tip=str(self.tip), payee=self.payee,
                under_root=False, path_from=None)
            return NOT_UNDER_A_ROOT
        if bare_roots:
            # A root no event explains: the path, if this commitment is under it, is only where an aggregator
            # keeps it.
            for url in holding:
                answer = ask(url, f'/commitments/{number}/{commitment}')
                try:
                    root, position = bytes.fromhex(answer['root'][2:]), answer['position']
                    path = [bytes.fromhex(node[2:]) for node in answer['path']]
                except (KeyError, TypeError, ValueError):
                    continue
                if as_hex(root) not in bare_roots or type(position) is not int:
                    continue
                membership = self.checked(number, commitment, root, position, path, 'aggregator',
                                          bare_roots[as_hex(root)], url=url)
                if membership is not None:
                    return membership
        return None

    def events(self, number, start_block):
        """The epoch's lists of leaves and its bare roots, as every endpoint shows them; None while they differ.

        Each list is (root, commitments, where it was recorded); a bare root is one recorded with no list.
        """
        topic = as_hex(number.to_bytes(32, 'big'))
        query = [{'address': self.mine, 'topics': [[LEAVES_RECORDED, ROOT_RECORDED], topic],
                  'fromBlock': hex(start_block), 'toBlock': 'latest'}]
        try:
            answers = [rpc('eth_getLogs', query) for rpc in self.rpcs]
        except (RpcError, OSError) as error:
            self.waiting('unavailable', 'next_block', f'no answer about the events: {type(error).__name__}')
            return None
        # An endpoint that is a block behind shows fewer events; what is believed is what all of them show.
        shown = [{(log['blockHash'], log['transactionHash'], log['logIndex'], tuple(log['topics']), log['data'])
                  for log in answer} for answer in answers]
        agreed = set.intersection(*shown)
        logs = sorted((log for log in answers[0]
                       if (log['blockHash'], log['transactionHash'], log['logIndex'], tuple(log['topics']),
                           log['data']) in agreed),
                      key=lambda log: (int(log['blockNumber'], 16), int(log['logIndex'], 16)))
        leaves, roots = [], {}
        for log in logs:
            where = dict(transaction=log['transactionHash'], block_number=int(log['blockNumber'], 16))
            if log['topics'][0] == LEAVES_RECORDED:
                leaves.append((log['topics'][2], list(decode(['bytes32[]'], bytes.fromhex(log['data'][2:]))[0]),
                               where))
            else:
                roots[log['topics'][2]] = where
        for root, _, _ in leaves:
            roots.pop(root, None)
        return leaves, roots

    def checked(self, number, commitment, root, position, path, path_from, where, url=None):
        """Check a position and a path against a root the mine shows recorded, by this program's own arithmetic
        and by the mine's own reading. Says `committed` and returns the proof's four values, or None."""
        word = bytes.fromhex(commitment[2:])
        if len(path) > LONGEST_PATH or not 0 <= position < 1 << len(path) or root_of(word, position, path) != root:
            return None
        ((recorded,), (under,)), block = self.read([
            ('rootRecorded(uint256,bytes32)', ['uint256', 'bytes32'], [number, root], ['bool']),
            ('commitmentUnderRoot(uint256,bytes32,uint256,bytes32[])',
             ['uint256', 'bytes32', 'uint256', 'bytes32[]'], [number, word, position, path], ['bool'])])
        if not (recorded and under):
            return None
        # A path counts as checked when the block that recorded its root is settled by the rule of the settings
        # file; when the fallback cutoff is too near to wait for that, when the root is first included.
        # By either rule, a count of blocks or a chain tag, as every endpoint shows it.
        recorded_at = where.get('block_number')
        settled = recorded_at is not None and recorded_at <= self.comparison.settled_through()
        if recorded_at is not None and not settled and max(block.block_timestamp, int(self.clock())) < self.cutoff:
            self.waiting('not_settled', 'next_block', 'the block that recorded the root is not settled yet')
            return None
        if path_from == 'aggregator':
            say('warning', code='path_only_at_aggregator', epoch=number, commitment=commitment, url=url,
                root=as_hex(root), detail='the root was recorded with the bare recordRoot, so no event lists the '
                'commitments under it: the path exists only where the aggregator keeps it. It was checked '
                'against the recorded root and is kept by this run; without it the claim cannot be proven')
        say('committed', epoch=number, commitment=commitment, tip=str(self.tip), payee=self.payee, under_root=True,
            root=as_hex(root), position=position, path=[as_hex(node) for node in path], path_from=path_from,
            **where, settled=settled if recorded_at is not None else None, checked_against='rootRecorded and commitmentUnderRoot, read through the settings file\'s '
            'endpoints', answers=self.comparison.label)
        return (True, root, position, path)


def main(argv=None):
    parser = options(__doc__.splitlines()[0])
    parser.add_argument('--receipt-seconds', type=float, default=60.0, help='how long a transaction is waited for')
    parser.add_argument('--aggregator', action='append', required=True,
                        help='the address of an aggregator on this machine; may be given several times, in the '
                        'order they are tried')
    parser.add_argument('--tip', type=int, default=0, help='the relay tip offered out of the reward, in token base '
                        'units (default: none)')
    parser.add_argument('--recipient-key-file', help='private-mode file holding the recipient key; required '
                        'to sign a paid tip before computing')
    parser.add_argument('--payee', help='the address the tip is paid to (default: the payee the first aggregator '
                        'that answers publishes, when a tip is offered)')
    parser.add_argument('--fallback-cutoff-seconds', type=int, default=FALLBACK_CUTOFF_SECONDS,
                        help='how long before the commitment deadline a commitment that is not on the chain is '
                        'recorded another way (default 300)')
    args = parser.parse_args(argv)
    try:
        Relayed(args).run()
    except Refused as refusal:
        say('refused', **refusal.fields)
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())

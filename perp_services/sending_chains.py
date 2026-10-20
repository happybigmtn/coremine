"""Which chains a program that sends transactions accepts: the local chain on this machine, or a chain with a
checked configuration.

A settings file is the user's to replace (chain_settings.py), and most of it states facts of the chain that the
programs act on: its number, gas token, kinds of block, settlement rule, replacement rule and the miner's waits.
For a public chain those facts are checked once, in a shipped file that a named configuration lists in
`configurations/checked-chains.json`, and a sending program accepts that chain only when every fact of the given
file is the checked one. What stays the user's are the
endpoints (a node of their own, another provider or an anvil fork of the chain on this machine), with the name and
provenance that describe them. Endpoints of a configured chain use HTTPS, or HTTP on this machine only.

Every chain number that no configuration lists is refused, as is the local chain number at an endpoint elsewhere.
That the endpoints really serve the chain named is checked by the endpoint comparison when a program connects.

This module is also the one rule for which addresses a program uses: `allowed(address, role, admission)` for an
endpoint, an aggregator and an address a service listens on, with one meaning of "on this machine" (`localhost`
or a loopback IP literal) for all of them; and it owns the explicit opt-in (`keep_mining.py --non-local-chain-id`)
for a chain number that has no checked configuration.

Admission is no authorization: it says that the settings file is one the program may send on, nothing about who
may send or with what.
"""
import ipaddress
import json
import re
from dataclasses import fields
from pathlib import Path
from urllib.parse import urlsplit

from perp_services.chain_settings import ChainSettings, load_chain_settings
from perp_services.chain_view import LOCAL_CHAIN_IDS

CHECKED_CHAINS = Path(__file__).resolve().parents[1] / 'configurations' / 'checked-chains.json'
USERS_OWN = frozenset({'name', 'endpoints', 'provenance'})

# What `admit` answers: the chain may be sent on as the local chain on this machine, through its checked
# configuration, or by the explicit opt-in for a chain number that has neither.
LOCAL, CONFIGURED, OPTED_IN = 'local', 'configured', 'opted_in'
# What an address is used for: an endpoint of the settings file, an aggregator the relayed miner speaks to, and
# an address a service listens on or answers to as its own (`host` or `host:port`, as in a Host header).
RPC, AGGREGATOR, LISTEN = 'rpc', 'aggregator', 'listen'
ROLES = (RPC, AGGREGATOR, LISTEN)


class NotAdmitted(Exception):
    """The settings file names a chain, or an endpoint, that a sending program does not use; the message says why."""


def checked_chains(registry=CHECKED_CHAINS):
    """{chain number: shipped settings file} from a registry of checked chains. Each entry is keyed by the chain
    number in canonical decimal and names its `configuration` and its `settings` file, relative to the repository
    root or absolute; the file must state that chain number. Anything else raises `ValueError`."""
    document = json.loads(Path(registry).read_text())
    if type(document) is not dict:
        raise ValueError(f'{registry}: a registry of checked chains is a JSON object')
    checked = {}
    for key, entry in document.items():
        if not re.fullmatch(r'[1-9][0-9]*', key):
            raise ValueError(f'{registry}: {key!r} is not a chain number in canonical decimal')
        if type(entry) is not dict or set(entry) != {'configuration', 'settings'} or not all(
                type(entry[field]) is str and entry[field] for field in entry):
            raise ValueError(f'{registry}: chain {key} needs exactly its configuration and settings file')
        path = Path(entry['settings'])
        path = path if path.is_absolute() else CHECKED_CHAINS.parents[1] / path
        if load_chain_settings(path).chain_id != int(key):
            raise ValueError(f'{registry}: the settings file of chain {key} names another chain')
        checked[int(key)] = path
    return checked


def admit(settings, checked=CHECKED_CHAINS, *, opt_in=None):
    """`LOCAL`, `CONFIGURED` or `OPTED_IN` for a settings file a sending program may use, with the checked chains
    of the registry `checked`; otherwise `NotAdmitted`.

    The local chain number is admitted with every endpoint on this machine, and never elsewhere. A chain number
    with a checked configuration is admitted when every fact of the file is the checked one. Any other chain
    number is admitted only when `opt_in` (`keep_mining.py --non-local-chain-id`) repeats it. Every endpoint of an
    admitted file passes `allowed(url, RPC, <the answer>)`."""
    if settings.chain_id in LOCAL_CHAIN_IDS:
        kind = LOCAL
    else:
        configured = checked_chains(checked)
        shipped = configured.get(settings.chain_id)
        if shipped is not None:
            expected = load_chain_settings(shipped)
            differing = [item.name for item in fields(ChainSettings)
                         if item.name not in USERS_OWN and getattr(settings, item.name) != getattr(expected, item.name)]
            if differing:
                raise NotAdmitted(f'chain {settings.chain_id}: the settings file differs from the checked '
                                  f'configuration {shipped.name} in {", ".join(differing)}; only the endpoints are '
                                  'the user\'s')
            kind = CONFIGURED
        elif opt_in is not None and opt_in == settings.chain_id:
            kind = OPTED_IN
        else:
            raise NotAdmitted(f'chain {settings.chain_id} has no checked configuration: a sending program uses the '
                              f'local chain on this machine or chain {", ".join(map(str, sorted(configured)))} only')
    refused = [endpoint.url for endpoint in settings.endpoints if not allowed(endpoint.url, RPC, kind)]
    elsewhere = sorted({_host(url) or '' for url in refused if not _on_this_machine(_host(url))})
    if elsewhere and kind == LOCAL:
        raise NotAdmitted(f'chain {settings.chain_id} at {elsewhere}: the local chain is used on this machine only')
    if refused:
        raise NotAdmitted(f'chain {settings.chain_id}: the endpoint {refused[0]!r} is refused: HTTPS, or HTTP '
                          'on this machine, with no credentials in the address')
    return kind


def allowed(address, role, chain=LOCAL):
    """Whether a program uses `address` in `role` on a chain that `admit` answered `chain` for.

    - `RPC`, an endpoint of the settings file: on the local chain, an address on this machine; on any other
      admitted chain, HTTPS anywhere or an address on this machine.
    - `AGGREGATOR`: an address on this machine; HTTPS anywhere too when the chain has a checked configuration.
    - `LISTEN`, `host` or `host:port`: a host on this machine. `chain` is not asked.

    A URL is HTTP or HTTPS with a well-formed host and no credentials, query or fragment. A host is on this machine
    when it is `localhost` or an IP literal in the loopback range (127.0.0.0/8, ::1, and an IPv4-mapped loopback
    address); a name or a shorthand such as `127.1` that a resolver might send to loopback is not."""
    if role not in ROLES:
        raise ValueError(f'no role {role!r}: one of {", ".join(ROLES)}')
    if role == LISTEN:
        try:
            host = urlsplit('//' + address).hostname if type(address) is str and address else None
            return host is not None and _well_formed_host(host) and _on_this_machine(host)
        except (ValueError, UnicodeError):
            return False
    parts = _url(address)
    if parts is None or parts.scheme not in ('http', 'https'):
        return False
    if _on_this_machine(parts.hostname):
        return True
    remote = (CONFIGURED, OPTED_IN) if role == RPC else (CONFIGURED,)
    return parts.scheme == 'https' and chain in remote


def _url(url):
    """The parts of a well-formed URL with a host, or None."""
    try:
        if type(url) is not str or not url or any(c.isspace() or ord(c) < 32 for c in url):
            return None
        parts = urlsplit(url)
        if (parts.username is not None or parts.password is not None or parts.query or parts.fragment
                or '#' in url or '\\' in url):
            return None
        if parts.port is not None and not 1 <= parts.port <= 65535:
            return None
        return parts if parts.hostname and _well_formed_host(parts.hostname) else None
    except (ValueError, UnicodeError):
        return None


def _host(url):
    try:
        return urlsplit(url).hostname
    except ValueError:
        return None


def _well_formed_host(host):
    if '%' in host or host.endswith('.'):
        return False
    try:
        ipaddress.ip_address(host)
        return True
    except ValueError:
        pass
    # Host names must survive IDNA conversion; no authority delimiters or empty labels.
    encoded = host.encode('idna').decode('ascii')
    return not any(not label or len(label) > 63 or label.startswith('-') or label.endswith('-')
                   or any(not (c.isalnum() or c == '-') for c in label) for label in encoded.split('.'))


def _on_this_machine(host):
    if host == 'localhost':
        return True
    try:
        address = ipaddress.ip_address(host)
    except ValueError:
        return False
    mapped = getattr(address, 'ipv4_mapped', None)
    return (mapped or address).is_loopback

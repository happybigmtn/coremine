"""Which chains a program that sends transactions accepts: the local chain on this machine, or a chain with a
checked configuration.

A settings file is the user's to replace (chain_settings.py), and most of it states facts of the chain that the
programs act on: its number, gas token, kinds of block, settlement rule, replacement rule and the miner's waits.
For a public chain those facts are checked once, in the shipped file of `CONFIGURED`, and a sending program
accepts that chain only when every fact of the given file is the checked one. What stays the user's are the
endpoints (a node of their own, another provider or an anvil fork of the chain on this machine), with the name and
provenance that describe them. Endpoints of a configured chain use HTTPS, or HTTP on this machine only.

Chain 998, the HyperEVM test network, is the only configured chain: it is the home of the first-playable
rehearsal. Every other chain number is refused, as is the local chain number at an endpoint elsewhere.
That the endpoints really serve the chain named is checked by the endpoint comparison when a program connects.

Admission is no authorization: it says that the settings file is one the program may send on, nothing about who
may send or with what.
"""
import ipaddress
from dataclasses import fields
from urllib.parse import urlsplit

from perp_services.chain_settings import CHAINS, ChainSettings, load_chain_settings
from perp_services.chain_view import LOCAL_CHAIN_IDS

LOCAL_HOSTS = frozenset({'127.0.0.1', 'localhost', '::1'})
CONFIGURED = {998: CHAINS / 'hyperevm-testnet.json'}
USERS_OWN = frozenset({'name', 'endpoints', 'provenance'})


class NotAdmitted(Exception):
    """The settings file names a chain, or an endpoint, that a sending program does not use; the message says why."""


def admit(settings):
    """'local' or 'configured' for a settings file a sending program may use; otherwise `NotAdmitted`."""
    hosts = sorted({urlsplit(endpoint.url).hostname or '' for endpoint in settings.endpoints})
    if settings.chain_id in LOCAL_CHAIN_IDS:
        if set(hosts) <= LOCAL_HOSTS:
            return 'local'
        raise NotAdmitted(f'chain {settings.chain_id} at {hosts}: the local chain is used on this machine only')
    checked = CONFIGURED.get(settings.chain_id)
    if checked is None:
        raise NotAdmitted(f'chain {settings.chain_id} has no checked configuration: a sending program uses the '
                          f'local chain on this machine or chain {", ".join(map(str, sorted(CONFIGURED)))} only')
    expected = load_chain_settings(checked)
    differing = [item.name for item in fields(ChainSettings)
                 if item.name not in USERS_OWN and getattr(settings, item.name) != getattr(expected, item.name)]
    if differing:
        raise NotAdmitted(f'chain {settings.chain_id}: the settings file differs from the checked configuration '
                          f'{checked.name} in {", ".join(differing)}; only the endpoints are the user\'s')
    for endpoint in settings.endpoints:
        if not endpoint_allowed(endpoint.url):
            raise NotAdmitted(f'chain {settings.chain_id}: the endpoint {endpoint.url!r} is refused: HTTPS, or HTTP '
                              'on this machine, with no credentials in the address')
    return 'configured'


def endpoint_allowed(url):
    """Whether `url` is an address a sending program may use on a configured chain: HTTPS, or HTTP on this
    machine, with no credentials, query or fragment, and a well-formed host name."""
    try:
        if type(url) is not str or not url or any(c.isspace() or ord(c) < 32 for c in url):
            return False
        parts = urlsplit(url)
        host, port = parts.hostname, parts.port
        if (not host or parts.username is not None or parts.password is not None or parts.query or parts.fragment
                or '#' in url or '\\' in url or '%' in host or host.endswith('.')):
            return False
        if port is not None and not 1 <= port <= 65535:
            return False
        try:
            loopback = ipaddress.ip_address(host).is_loopback
        except ValueError:
            loopback = host == 'localhost'
            # Host names must survive IDNA conversion; no authority delimiters or empty labels.
            encoded = host.encode('idna').decode('ascii')
            if any(not label or len(label) > 63 or label.startswith('-') or label.endswith('-')
                   or any(not (c.isalnum() or c == '-') for c in label) for label in encoded.split('.')):
                return False
        return parts.scheme == 'https' or parts.scheme == 'http' and loopback
    except (ValueError, UnicodeError):
        return False

"""The settings file of a chain: everything about a chain that a client must know, in one file.

One file per chain, which the user can replace (docs/specs/prrp/deployment-and-gates.md, section
4.1, item 3). The files and the schema they are checked against are in `perp_services/chains/`.
No chain number, endpoint address or block size is written in this module: it only loads a file.
These are settings of clients and services; none is a rule of a contract or establishes finality.
"""
from dataclasses import dataclass, field
import json
from pathlib import Path
import re

CHAINS = Path(__file__).resolve().parent / 'chains'
SCHEMA = CHAINS / 'chain-settings.schema.json'


class InvalidChainSettings(Exception):
    """The file is not a settings file by the published schema; the message says where and why."""


@dataclass(frozen=True)
class Endpoint:
    url: str
    operator: str  # the party that runs it
    trusted: bool  # only the user marks an endpoint as trusted, as for a node the user runs
    requests_per_minute: int | None = None  # absent means unknown, never unlimited
    request_limit_provenance: str | None = None


@dataclass(frozen=True)
class GasToken:
    symbol: str
    decimals: int


@dataclass(frozen=True)
class BlockKind:
    name: str
    gas_limit: int
    interval_seconds: int | None  # None when blocks are produced on demand


@dataclass(frozen=True)
class Settled:
    """What counts as settled. For accounting only: never for a price, a quote or a deadline."""
    rule: str  # 'block_count' or 'chain_tag'
    blocks: int | None  # block_count: a block at height h is settled once the latest is at h + blocks - 1
    tag: str | None  # chain_tag: the block the chain itself names by this tag, and every block below it
    used_for: str


@dataclass(frozen=True)
class MinerSettings:
    start_wait_seconds_min: int
    start_wait_seconds_max: int
    proof_margin_seconds: int


@dataclass(frozen=True)
class ChainSettings:
    name: str
    chain_id: int
    endpoints: tuple
    gas_token: GasToken
    block_kinds: tuple
    address_uses_one_block_kind_at_a_time: bool
    pending_transactions_per_address: int | None
    stuck_transaction_replacement: dict
    signing_block_max_age_seconds: int
    settled: Settled
    miner: MinerSettings
    event_query_max_block_range: int
    provenance: dict
    measurement: dict = field(default_factory=dict)
    read_gas_budget: int | None = None  # a planning budget; None until this chain records one


_TYPES = dict(object=dict, array=list, string=str, integer=int, boolean=bool, null=type(None))


def _problems(value, schema, where):
    """Why `value` does not meet `schema`, for the part of JSON Schema the published schema uses."""
    if 'const' in schema:
        return [] if _same(value, schema['const']) else [f'{where}: must be {schema["const"]!r}']
    if 'enum' in schema:
        return ([] if any(_same(value, allowed) for allowed in schema['enum'])
                else [f'{where}: must be one of {schema["enum"]!r}'])
    if 'oneOf' in schema:
        failures = [_problems(value, option, where) for option in schema['oneOf']]
        if sum(not failure for failure in failures) == 1:
            return []
        return [f'{where}: must match exactly one of {len(failures)} forms'] + min(failures, key=len)
    if 'type' in schema:
        names = schema['type'] if type(schema['type']) is list else [schema['type']]
        if not any(type(value) is _TYPES[name] for name in names):
            return [f'{where}: must be of type {" or ".join(names)}']
    found = []
    if type(value) is int and 'minimum' in schema and value < schema['minimum']:
        found.append(f'{where}: must be at least {schema["minimum"]}')
    if type(value) is str:
        if len(value) < schema.get('minLength', 0):
            found.append(f'{where}: must not be empty')
        if 'pattern' in schema and not re.search(schema['pattern'], value):
            found.append(f'{where}: must match {schema["pattern"]}')
    if type(value) is list:
        if len(value) < schema.get('minItems', 0):
            found.append(f'{where}: must hold at least {schema["minItems"]}')
        for index, item in enumerate(value):
            found += _problems(item, schema.get('items', {}), f'{where}[{index}]')
    if type(value) is dict:
        properties, extra = schema.get('properties', {}), schema.get('additionalProperties', True)
        found += [f'{where}.{name}: is required' for name in schema.get('required', ()) if name not in value]
        for name, item in value.items():
            if name in properties:
                found += _problems(item, properties[name], f'{where}.{name}')
            elif extra is False:
                found.append(f'{where}.{name}: is not a setting of the schema')
            elif type(extra) is dict:
                found += _problems(item, extra, f'{where}.{name}')
    return found


def _same(value, other):
    return type(value) is type(other) and value == other


def load_chain_settings(path):
    """Load the settings file at `path`, checked against the published schema."""
    path = Path(path)
    try:
        document = json.loads(path.read_text())
    except (OSError, ValueError) as error:
        raise InvalidChainSettings(f'{path}: cannot be read as a settings file: {error}') from error
    problems = _problems(document, json.loads(SCHEMA.read_text()), 'settings')
    if not problems:
        for endpoint in document['endpoints']:
            provenance = endpoint.get('request_limit_provenance')
            if endpoint.get('requests_per_minute') is not None and (
                    not isinstance(provenance, str) or not provenance.strip()):
                problems.append('settings.endpoints: a known request cap requires provenance')
        addresses = [endpoint['url'] for endpoint in document['endpoints']]
        kinds = [kind['name'] for kind in document['block_kinds']]
        wait = document['miner']['start_wait_seconds']
        if len(set(addresses)) != len(addresses):
            problems.append('settings.endpoints: the same address is listed twice')
        if len(set(kinds)) != len(kinds):
            problems.append('settings.block_kinds: the same name is listed twice')
        if wait['min'] > wait['max']:
            problems.append('settings.miner.start_wait_seconds: min is above max')
    if problems:
        raise InvalidChainSettings(f'{path}: ' + '; '.join(problems))
    settled, miner = document['settled'], document['miner']
    return ChainSettings(
        name=document['name'],
        chain_id=document['chain_id'],
        endpoints=tuple(Endpoint(**endpoint) for endpoint in document['endpoints']),
        gas_token=GasToken(**document['gas_token']),
        block_kinds=tuple(BlockKind(**kind) for kind in document['block_kinds']),
        address_uses_one_block_kind_at_a_time=document['address_uses_one_block_kind_at_a_time'],
        pending_transactions_per_address=document['pending_transactions_per_address'],
        stuck_transaction_replacement=dict(document['stuck_transaction_replacement']),
        signing_block_max_age_seconds=document['signing_block_max_age_seconds'],
        settled=Settled(settled['rule'], settled.get('blocks'), settled.get('tag'), settled['used_for']),
        miner=MinerSettings(miner['start_wait_seconds']['min'], miner['start_wait_seconds']['max'],
                            miner['proof_margin_seconds']),
        event_query_max_block_range=document['event_query_max_block_range'],
        provenance=dict(document['provenance']), read_gas_budget=document.get('read_gas_budget'),
        measurement=dict(document.get('measurement', {})))

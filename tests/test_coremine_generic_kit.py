"""The kit is generic: PRRP is one named configuration, not a name written into the kit's sources.

The seam is the tracked source tree. Kit sources are the contracts a configuration builds on, the configuration
and build tooling, the miner, the reference model, the services and the Solana program and client. PRRP's own
pieces (its contract adapters, chain layers and release approvals, its reference constants and published vectors,
its named configuration files) live under a PRRP configuration path and may name PRRP freely.

A kit source may still carry a few exact strings that contain "prrp" because they are bytes or identifiers that
other parties already depend on, never as a name: the hash labels of the protocol, the published schema
identifier of a chain settings file, and citations of the inherited protocol specification by its path.
"""
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

KIT_SOURCES = (
    'contracts/perp/src/', 'contracts/perp/chains/', 'coremine/', 'perp_miner/', 'perp_reference/',
    'perp_services/',
    'solana/programs/solana/src/', 'solana/programs/token-gate/src/', 'solana/client/', 'solana/tools/',
)
SOURCE_SUFFIXES = ('.sol', '.py', '.c', '.h', '.rs', '.ts', 'Makefile')
PRRP_CONFIGURATION = ('coremine/configurations/prrp/',)

# Exact strings a kit source may contain, and why.
PROTOCOL_STRINGS = (
    'PRRP-tip',              # hash label of a commitment with tip terms (published vectors depend on it)
    'PRRP-mine-tip',         # hash label of a recipient's tip consent
    'PRRP-airdrop',          # hash label of an airdrop leaf
    'prrp-chain-settings/1',  # published schema identifier every chain settings file names
    'docs/specs/prrp/',      # citation of the inherited protocol specification
    'docs/specs/prrp-emission-vectors/',  # citation of the published emission vectors' description
)


def kit_files():
    tracked = subprocess.run(['git', '-C', str(ROOT), 'ls-files', '-co', '--exclude-standard'], check=True,
                             capture_output=True, text=True).stdout.splitlines()
    for name in tracked:
        if (name.startswith(KIT_SOURCES) and name.endswith(SOURCE_SUFFIXES)
                and not name.startswith(PRRP_CONFIGURATION) and (ROOT / name).is_file()):
            yield name


class KitSourcesNamePrrpOnlyInItsConfiguration(unittest.TestCase):
    def test_the_scan_covers_the_kit(self):
        files = set(kit_files())
        for expected in ('contracts/perp/src/core/CoreMine.sol', 'coremine/configuration.py',
                         'perp_miner/keep_mining.py', 'perp_miner/src/miner.c', 'perp_reference/mining.py',
                         'perp_services/sending_chains.py', 'solana/client/worker.ts'):
            self.assertIn(expected, files)

    def test_no_kit_source_names_prrp_outside_the_prrp_configuration(self):
        found = []
        for name in kit_files():
            for number, line in enumerate((ROOT / name).read_text(errors='replace').splitlines(), 1):
                rest = line
                for allowed in PROTOCOL_STRINGS:
                    rest = rest.replace(allowed, '')
                if re.search('prrp', rest, re.IGNORECASE):
                    found.append(f'{name}:{number}: {line.strip()}')
        self.assertEqual(found, [], '\n' + '\n'.join(found))

    def test_no_kit_source_names_a_prrp_public_chain(self):
        """Chain 998 (HyperEVM's test network) and 99801 (Elysium's) are where PRRP releases; which public
        chains a sending program accepts is configuration data, not kit source."""
        found = []
        for name in kit_files():
            if name.startswith('solana/'):
                continue
            for number, line in enumerate((ROOT / name).read_text(errors='replace').splitlines(), 1):
                if re.search(r'(?<![0-9_.,x])(998|99801)(?![0-9_.,])', line):
                    found.append(f'{name}:{number}: {line.strip()}')
        self.assertEqual(found, [], '\n' + '\n'.join(found))


class GenericLayerTestConfiguration(unittest.TestCase):
    """The forge profile `evm` runs the core mine through the generic EVM layer with the `ChainConfiguration` of
    `configurations/copper-local.json` that is kept in contracts/perp/test/chains/evm/configuration/. It is what
    `python -m coremine.build` generates for that configuration, byte for byte."""

    def test_the_kept_chain_configuration_is_the_generated_one(self):
        import tempfile
        from coremine.configuration import generate
        with tempfile.TemporaryDirectory(prefix='generic-layer-configuration-') as directory:
            generated = generate(ROOT / 'configurations/copper-local.json', directory) / 'ChainConfiguration.sol'
            self.assertEqual((ROOT / 'contracts/perp/test/chains/evm/configuration/ChainConfiguration.sol').read_text(),
                             generated.read_text())


if __name__ == '__main__':
    unittest.main()

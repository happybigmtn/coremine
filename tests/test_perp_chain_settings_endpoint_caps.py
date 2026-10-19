"""User-supplied endpoint caps, loaded without contacting any endpoint (upstreamed from PRRP by Coremine ticket 10)."""
import json
from pathlib import Path
import tempfile
import unittest

from perp_services.chain_settings import CHAINS, Endpoint, InvalidChainSettings, load_chain_settings


class EndpointCapsTest(unittest.TestCase):
    def load(self, **fields):
        document = json.loads((CHAINS / 'local.json').read_text())
        document['endpoints'][0].update(fields)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'settings.json'
            path.write_text(json.dumps(document))
            return load_chain_settings(path)

    def test_explicit_client_cap_and_provenance_survive_loading(self):
        settings = self.load(requests_per_minute=1,
                             request_limit_provenance='explicit client policy; not provider capacity')
        endpoint = settings.endpoints[0]
        self.assertEqual(endpoint.requests_per_minute, 1)
        self.assertEqual(endpoint.request_limit_provenance,
                         'explicit client policy; not provider capacity')
        self.assertEqual(settings.chain_id, 31337)
        self.assertEqual(settings.settled.blocks, 1)

    def test_absent_and_null_caps_remain_unknown(self):
        for fields in ({}, {'requests_per_minute': None, 'request_limit_provenance': None}):
            with self.subTest(fields=fields):
                endpoint = self.load(**fields).endpoints[0]
                self.assertIsNone(endpoint.requests_per_minute)
                self.assertIsNone(endpoint.request_limit_provenance)

    def test_existing_three_argument_endpoint_construction_keeps_unknown_defaults(self):
        endpoint = Endpoint('http://127.0.0.1:1', 'user', True)
        self.assertIsNone(endpoint.requests_per_minute)
        self.assertIsNone(endpoint.request_limit_provenance)
        self.assertIs(endpoint.trusted, True)

    def test_known_cap_requires_nonblank_provenance(self):
        for provenance in (None, '', '  ', '\t\n'):
            with self.subTest(provenance=provenance):
                with self.assertRaises(InvalidChainSettings):
                    self.load(requests_per_minute=60, request_limit_provenance=provenance)
        with self.assertRaises(InvalidChainSettings):
            self.load(requests_per_minute=60)

    def test_cap_must_be_a_positive_integer_and_unrelated_fields_stay_refused(self):
        for cap in (0, -1, True, 1.5, '60'):
            with self.subTest(cap=cap):
                with self.assertRaises(InvalidChainSettings):
                    self.load(requests_per_minute=cap, request_limit_provenance='client policy')
        with self.assertRaises(InvalidChainSettings):
            self.load(unlimited_requests=True)

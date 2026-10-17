"""Native32 transcript/parity and actual C checkpoint continuation, without a chain."""

import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from coremine.solana_reference import NativeDomain, prove

ROOT = Path(__file__).resolve().parents[1]
VECTORS = json.loads((ROOT / "docs/specs/perp-mining-vectors/vectors.json").read_text())
MODULUS = int(VECTORS["modulus"]["N"], 16)
RELEASED = [
    "--commit-deadline",
    "1000000000",
    "--settled-tag",
    "finalized",
    "--tag-boundary-report",
    "500:0x" + "a7" * 32 + ":1000000003:505",
    "--tag-boundary-report",
    "500:0x" + "a7" * 32 + ":1000000003:505",
]


class NativeMinerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build = tempfile.mkdtemp(prefix="coremine-native-miner-build-")
        cls.addClassCleanup(shutil.rmtree, cls.build)
        subprocess.run(
            ["make", "-s", "-C", str(ROOT / "perp_miner"), f"BUILD={cls.build}"],
            check=True,
        )
        cls.miner = str(Path(cls.build) / "perp-miner")

    def setUp(self):
        self.directory = tempfile.mkdtemp(prefix="coremine-native-values-")
        self.addCleanup(shutil.rmtree, self.directory)
        self.domain = NativeDomain(
            bytes([7]) * 32,
            bytes([8]) * 32,
            bytes([9]) * 32,
            MODULUS,
            1000,
            1,
            bytes([10]) * 32,
            bytes([11]) * 32,
        )

    def arguments(self, domain=None):
        d = domain or self.domain
        return [
            "--dir",
            self.directory,
            "--genesis",
            "0x" + d.genesis.hex(),
            "--program",
            "0x" + d.program.hex(),
            "--currency",
            "0x" + d.currency.hex(),
            "--modulus",
            hex(d.modulus),
            "--squarings",
            str(d.squarings),
            "--rounds",
            "64",
            "--epoch",
            str(d.epoch),
            "--seed",
            "0x" + d.seed.hex(),
            "--recipient",
            "0x" + d.recipient.hex(),
            "--spacing",
            "8",
            "--digit-bits",
            "8",
        ]

    def run_miner(self, command, *extra, domain=None, expected=0):
        result = subprocess.run(
            [self.miner, command, *self.arguments(domain), *extra],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
        return {row["step"]: row for row in map(json.loads, result.stdout.splitlines())}

    def test_native_c_proof_matches_independent_python_and_reuses_checkpoint(self):
        expected = prove(self.domain)
        computed = self.run_miner("native-run")
        self.assertEqual(computed["result"]["commitment"], expected["commitment"])
        self.assertNotIn("release", computed)
        proof = self.run_miner("native-prove", *RELEASED)
        data = bytes.fromhex(expected["proof_data"][2:])
        self.assertEqual(
            int(proof["base"]["g"], 16), int.from_bytes(data[256:512], "little")
        )
        self.assertEqual(
            int(proof["release"]["y"], 16), int.from_bytes(data[512:768], "little")
        )
        self.assertEqual(
            int(proof["proof"]["pi"], 16), int.from_bytes(data[768:1024], "little")
        )
        self.assertEqual(proof["prime"]["hint"], expected["hint"])
        self.assertEqual(proof["prime"]["prime"], expected["candidate"])
        self.assertTrue(proof["resume"]["resumed"])
        self.assertEqual(proof["result"]["squarings_this_run"], 0)
        self.assertEqual(
            proof["start"]["recipient"], "0x" + self.domain.recipient.hex()
        )
        self.assertEqual(Path(self.directory).stat().st_mode & 0o777, 0o700)
        self.assertEqual(
            Path(proof["result"]["saved_values_file"]).stat().st_mode & 0o777, 0o600
        )

    def test_native_release_guard_withholds_before_confirmed_boundary(self):
        lines = self.run_miner(
            "native-prove",
            "--commit-deadline",
            "9999999999",
            "--settled-tag",
            "finalized",
            expected=2,
        )
        self.assertNotIn("release", lines)
        self.assertNotIn("prime", lines)
        self.assertNotIn("proof", lines)

    def test_native_domain_fields_partition_saved_values(self):
        original = self.run_miner("native-run")
        fields = ["genesis", "program", "currency", "recipient", "seed"]
        from dataclasses import replace

        for field in fields:
            changed = replace(self.domain, **{field: bytes([13]) * 32})
            with self.subTest(field=field):
                other = self.run_miner("native-run", domain=changed)
                self.assertFalse(other["resume"]["resumed"])
                self.assertNotEqual(
                    other["result"]["saved_values_file"],
                    original["result"]["saved_values_file"],
                )
                self.assertNotEqual(
                    other["result"]["commitment"], original["result"]["commitment"]
                )

    def test_native_paid_terms_are_committed_before_release_and_reproduced_after_boundary(self):
        # Actual old worker evidence: direct computation still releases only
        # after independently supplied finalized boundary reports.
        direct = self.run_miner("native-run")
        self.assertNotIn("release", direct)
        released = self.run_miner("native-prove", *RELEASED)
        self.assertIn("release", released)
        self.assertIn("proof", released)
        from perp_reference.mining import keccak, word
        fingerprint = bytes.fromhex(released["release"]["fingerprint"][2:])
        expected = "0x" + keccak(b"Coremine-solana-tip-v1" + fingerprint + word(2) + bytes([0]) + bytes(32)).hex()
        paid = self.run_miner("native-run", "--tip", "2", "--budget", "5")
        self.assertEqual(paid["result"]["commitment"], expected)
        self.assertTrue(paid["resume"]["resumed"])
        for row in paid.values():
            self.assertTrue(set(row).isdisjoint({"y", "fingerprint", "prime", "hint", "pi"}))
        guarded = self.run_miner("native-prove", "--tip", "2", "--budget", "5",
            "--commit-deadline", "9999999999", "--settled-tag", "finalized", expected=2)
        for key in ["release", "prime", "proof"]:
            self.assertNotIn(key, guarded)
        proof = self.run_miner("native-prove", "--tip", "2", "--budget", "5", *RELEASED)
        self.assertEqual(proof["result"]["commitment"], expected)
        self.assertEqual(proof["release"]["fingerprint"], released["release"]["fingerprint"])
        self.assertEqual(proof["proof"]["pi"], released["proof"]["pi"])
        self.assertEqual(proof["result"]["squarings_this_run"], 0)
        self.assertEqual(self.run_miner("native-run")["result"]["commitment"], direct["result"]["commitment"])

    def test_native_paid_route_tag_full_address_units_and_caps(self):
        from perp_reference.mining import keccak, word
        released = self.run_miner("native-prove", *RELEASED)
        fingerprint = bytes.fromhex(released["release"]["fingerprint"][2:])
        commitments = []
        for payee in [bytes(32), bytes([12])*32]:
            with self.subTest(payee=payee.hex()):
                opts = ["--tip", "2", "--budget", "5", "--native-payee", "0x"+payee.hex()]
                paid = self.run_miner("native-run", *opts)
                expected = "0x"+keccak(b"Coremine-solana-tip-v1"+fingerprint+word(2)+bytes([1])+payee).hex()
                self.assertEqual(paid["result"]["commitment"], expected)
                self.assertEqual(paid["terms"]["payee"], "0x"+payee.hex())
                self.assertTrue(paid["terms"]["payee_present"])
                commitments.append(expected)
        open_route = self.run_miner("native-run", "--tip", "2", "--budget", "5")
        self.assertNotIn(open_route["result"]["commitment"], commitments)
        for opts in [ ["--tip",str(1<<64),"--budget",str(1<<64)],
            ["--tip","6","--budget","5"], ["--tip","2"],
            ["--tip","0","--native-payee","0x"+"00"*32],
            ["--tip","2","--budget","5","--native-payee","0x"+"ab"*20] ]:
            with self.subTest(refused=opts): self.run_miner("native-run", *opts, expected=2)
        maximal = self.run_miner("native-run", "--tip",str((1<<64)-1),"--budget",str((1<<64)-1))
        self.assertEqual(maximal["result"]["commitment"], "0x"+keccak(b"Coremine-solana-tip-v1"+fingerprint+word((1<<64)-1)+bytes([0])+bytes(32)).hex())

    def test_native_refuses_partial_primality_and_positive_tip_without_budget(self):
        self.run_miner("native-run", "--rounds", "63", expected=2)
        self.run_miner("native-run", "--tip", "1", expected=2)
        self.run_miner("native-run", "--recipient", "0x" + "ab" * 20, expected=2)

    def test_interrupted_native_work_restarts_from_durable_saved_values(self):
        from dataclasses import replace

        domain = replace(self.domain, squarings=1 << 18)
        command = [
            self.miner,
            "native-run",
            *self.arguments(domain),
            "--report-every",
            "1024",
        ]
        process = subprocess.Popen(
            command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
        )
        self.addCleanup(lambda: process.poll() is None and process.kill())
        for line in process.stdout:
            if json.loads(line)["step"] == "saved":
                process.terminate()
                break
        process.communicate(timeout=5)
        resumed = self.run_miner("native-run", domain=domain)
        self.assertTrue(resumed["resume"]["resumed"])
        self.assertGreater(resumed["resume"]["squarings_done"], 0)
        self.assertLess(resumed["result"]["squarings_this_run"], domain.squarings)
        self.assertEqual(
            resumed["result"]["commitment"],
            self.run_miner("native-run", domain=domain)["result"]["commitment"],
        )

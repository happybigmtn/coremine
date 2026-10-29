"""index.py's resource rows against the real asset scanner (GW-R1; Codex P3 on bce76bc5, 51e93a67, b346bfc7): a
product file byte-identical to a reference resource is rejected by name, and one identical to a third-party library
is a warning. Synthetic payloads in a temporary tree."""
import hashlib, json, os, subprocess, sys, tempfile, unittest
TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.abspath(os.path.join(TOOLS, '..', '..', '..', '..', '..'))
SCANNER = os.path.join(ROOT, 'scripts', 'check-reference-assets')
COMMITTED = os.path.join(TOOLS, '..', 'reference-resources.json')
sys.path.insert(0, TOOLS)
import index  # noqa: E402


def scan(index_path, tree):
    return subprocess.run([sys.executable, '-I', SCANNER, '--index', index_path, tree], capture_output=True, text=True)


class Resources(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')); self.addCleanup(self.tmp.cleanup)
        self.tree = os.path.join(self.tmp.name, 'product'); os.makedirs(self.tree)

    def payload(self, name, body):
        open(os.path.join(self.tree, name), 'wb').write(body)
        return {'sha256': hashlib.sha256(body).hexdigest(), 'size': len(body)}

    def write_index(self, records):
        doc = index.resources_doc(index.resource_rows(records))
        p = os.path.join(self.tmp.name, 'reference-resources.json'); json.dump(doc, open(p, 'w')); return p

    def test_rows_carry_the_scanners_urls_list(self):
        rows = index.resource_rows([{'url': 'https://assets.egcdn.com/a.png', 'mime': 'image/png', 'size': 3, 'sha256': 'ab'}])
        self.assertEqual(rows[0]['urls'], ['https://assets.egcdn.com/a.png'])
        self.assertEqual(rows[0]['class'], 'reference')

    def test_a_reference_match_is_rejected_by_name(self):
        hit = self.payload('felt.png', b'reference felt bytes')
        p = self.write_index([{'url': 'https://assets.egcdn.com/felt.png', 'mime': 'image/png', **hit}])
        out = scan(p, self.tree)
        self.assertEqual(out.returncode, 1, out.stdout + out.stderr)
        self.assertIn('REFERENCE ASSET: ', out.stdout); self.assertIn('https://assets.egcdn.com/felt.png', out.stdout)

    def test_a_third_party_match_is_a_warning(self):
        hit = self.payload('jquery.min.js', b'an open library')
        p = self.write_index([{'url': 'https://code.jquery.com/jquery-3.7.0.min.js', 'mime': 'application/javascript', **hit}])
        out = scan(p, self.tree)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertIn('warning: ', out.stdout); self.assertIn('third-party https://code.jquery.com/jquery-3.7.0.min.js', out.stdout)

    def test_the_committed_index_drives_both_scanner_paths(self):
        rows = json.load(open(COMMITTED))['resources']
        ref = next(r for r in rows if r['class'] == 'reference' and r.get('bytes'))
        third = next(r for r in rows if r['class'] == 'third-party' and r.get('bytes'))
        # stand-in payloads: the committed rows with their hashes swapped for two synthetic files'
        a = self.payload('a.bin', b'stand-in for ' + ref['urls'][0].encode())
        b = self.payload('b.bin', b'stand-in for ' + third['urls'][0].encode())
        doc = json.load(open(COMMITTED))
        for r in doc['resources']:
            if r['urls'] == ref['urls']: r.update(sha256=a['sha256'], bytes=a['size'])
            if r['urls'] == third['urls']: r.update(sha256=b['sha256'], bytes=b['size'])
        p = os.path.join(self.tmp.name, 'committed.json'); json.dump(doc, open(p, 'w'))
        out = scan(p, self.tree)
        self.assertEqual(out.returncode, 1, out.stdout + out.stderr)
        self.assertIn(f'is byte-identical to {ref["urls"][0]}', out.stdout)
        self.assertIn(f'third-party {third["urls"][0]}', out.stdout)


if __name__ == '__main__':
    unittest.main()

"""Regression tests for the craps REA tools (standard library only).
Run: python3 -I games/craps/validation/rea-baseline/tools/test_tools.py"""
import os, sys, unittest
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


class MotionSegments(unittest.TestCase):
    """analyse.segments: camera moves found in a per-frame energy series."""

    def test_a_move_that_settles_inside_the_window_is_complete(self):
        import analyse
        tt = [0, 100, 200, 300, 400, 500, 600, 700, 800, 900]
        ee = [0, 0, 5, 9, 9, 5, 0, 0, 0, 0]
        segs = analyse.segments(tt, ee)
        self.assertEqual([(s['start'], s['end'], s['complete']) for s in segs], [(200, 500, True)])

    def test_a_move_still_active_at_the_observation_boundary_is_incomplete(self):
        # the screencast stopped while the camera was still travelling (small-music-c1/8)
        import analyse
        tt = [0, 100, 200, 300, 400, 500]
        ee = [0, 0, 0, 5, 9, 9]
        segs = analyse.segments(tt, ee)
        self.assertEqual(len(segs), 1)
        self.assertFalse(segs[0]['complete'])
        self.assertEqual(segs[0]['start'], 300)

    def test_incompleteness_survives_gap_merging(self):
        import analyse
        tt = [0, 100, 200, 300, 400, 500, 600, 700]
        ee = [0, 5, 9, 9, 0, 5, 9, 9]   # 100 ms gap, then motion runs off the end
        segs = analyse.segments(tt, ee)
        self.assertEqual([(s['start'], s['end'], s['complete']) for s in segs], [(100, 700, False)])


def roll(session, rnd, back=(3500, 4900), **extra):
    """A minimal analysed desktop roll: result 3700 ms after the press, camera return `back` from the result."""
    r = {'session': session, 'device': 'desktop', 'round': rnd, 'total': 8, 'win': False, 'kind': 'point-neutral',
         'ms': {'press': 160, 'result': 3700, 'bets_open': 7600},
         'ms_from_result': {'result': 0, 'bets_open': 3900}}
    if back:
        r['ms_from_result']['cam_back_start'] = back[0]; r['ms']['cam_back_start'] = back[0] + 3700
        if back[1] is not None:
            r['ms_from_result']['cam_back_end'] = back[1]; r['ms']['cam_back_end'] = back[1] + 3700
    r.update(extra)
    return r


def band(C, dev, beat):
    return [b for b in C['profiles']['normal'][dev]['beats'] if b['beat'] == beat and b['branch'] == 'all'][0]


class TruncatedCameraSamples(unittest.TestCase):
    """aggregate.build: a camera move cut off by the end of a screencast never sets an end or duration band."""

    def test_a_flagged_incomplete_return_contributes_no_duration(self):
        import aggregate
        rows = [roll('s', k, video_end_ms=12000) for k in (1, 2, 3)]
        rows.append(roll('s', 4, back=(3600, None), video_end_ms=3800 + 3700, cam_back_incomplete=True))
        _, C = aggregate.build(rows)
        self.assertEqual(band(C, 'desktop', 'cam_back_duration')['observed']['min'], 1400)
        self.assertEqual(band(C, 'desktop', 'cam_back_duration')['observed']['n'], 3)
        self.assertEqual(band(C, 'desktop', 'cam_back_end')['observed']['min'], 4900)
        self.assertEqual(band(C, 'desktop', 'cam_back_start')['observed']['n'], 4)  # the onset was observed
        self.assertIn({'session': 's', 'round': 4, 'move': 'cam_back', 'reason': 'flagged incomplete by analyse.py'},
                      C['incomplete_camera_samples'])

    def test_a_legacy_final_roll_is_treated_as_cut_off(self):
        # rows analysed before the boundary was recorded (no video_end_ms): the driver stopped the screencast
        # as soon as the final roll's message cleared, so that roll's return cannot be shown complete
        import aggregate
        rows = [roll('s', k) for k in (1, 2, 3)] + [roll('s', 4, back=(3660, 3821))]
        _, C = aggregate.build(rows)
        self.assertEqual(band(C, 'desktop', 'cam_back_duration')['observed']['n'], 3)
        self.assertEqual(band(C, 'desktop', 'cam_back_duration')['observed']['min'], 1400)
        self.assertEqual(C['incomplete_camera_samples'][0]['round'], 4)

    def test_a_complete_final_roll_with_a_recorded_boundary_counts(self):
        import aggregate
        rows = [roll('s', k, video_end_ms=12000) for k in (1, 2, 3)] + [roll('s', 4, back=(3500, 5000), video_end_ms=12000)]
        _, C = aggregate.build(rows)
        self.assertEqual(band(C, 'desktop', 'cam_back_duration')['observed']['n'], 4)
        self.assertEqual(C['incomplete_camera_samples'], [])


BASE = os.path.dirname(HERE)


class CommittedBands(unittest.TestCase):
    """The committed aggregates are exactly what the tools make from the committed rows."""

    def test_committed_aggregates_regenerate_from_rounds_jsonl(self):
        import aggregate, json
        rows = [json.loads(l) for l in open(os.path.join(BASE, 'rounds.jsonl')) if l.strip()]
        D, C = aggregate.build(rows)
        self.assertEqual(json.loads(json.dumps(C)), json.load(open(os.path.join(BASE, 'cadence-bands.json'))))
        self.assertEqual(json.loads(json.dumps(D)), json.load(open(os.path.join(BASE, 'distributions.json'))))

    def test_no_committed_camera_duration_comes_from_a_cut_off_move(self):
        import json
        C = json.load(open(os.path.join(BASE, 'cadence-bands.json')))
        cut = {(x['session'], x['round']) for x in C['incomplete_camera_samples']}
        self.assertIn(('small-music-c1', 8), cut)
        self.assertIn(('trial-desktop-3rolls', 3), cut)
        for dev, p in C['profiles']['normal'].items():
            for b in p['beats']:
                if b['beat'] == 'cam_back_duration':
                    self.assertGreaterEqual(b['observed']['min'], 400, f'{dev}/{b["branch"]}')

    def test_check_cadence_requires_the_incomplete_sample_record(self):
        import json, subprocess, tempfile
        C = json.load(open(os.path.join(BASE, 'cadence-bands.json')))
        run = lambda c: subprocess.run([sys.executable, '-I', os.path.join(HERE, 'check_cadence.py'), c], capture_output=True, text=True)
        with tempfile.TemporaryDirectory() as t:
            ok = os.path.join(t, 'ok.json')
            with open(ok, 'w') as f: json.dump(C, f)
            self.assertEqual(run(ok).returncode, 0)
            del C['incomplete_camera_samples']
            bad = os.path.join(t, 'bad.json')
            with open(bad, 'w') as f: json.dump(C, f)
            r = run(bad)
            self.assertEqual(r.returncode, 1, r.stdout)
            self.assertIn('incomplete_camera_samples', r.stdout)


STUB_NODE = """#!/bin/bash
# stands in for node: $1 is the tool, $2 the output dir
case "$(basename "$1")" in
  launch.mjs) echo launched > "$2/entry-url.private.txt"; [ "${STUB_FAIL:-}" = launch ] && exit 3
              if [ -n "${HOLD:-}" ]; then echo held; exec sleep 30; fi ;;
  rounds.mjs) [ "${STUB_FAIL:-}" = rounds ] && { echo boom; exit 4; }; echo "done rounds $4" ;;
esac
exit 0
"""


class Campaign(unittest.TestCase):
    """campaign.sh: private output only, and an exit status that reports the capture."""

    def run_campaign(self, root, *args, **env):
        import subprocess
        stub = os.path.join(root, 'node'); open(stub, 'w').write(STUB_NODE); os.chmod(stub, 0o755)
        e = {k: v for k, v in os.environ.items() if k not in ('HOLD', 'OUT_ROOT')}
        e.update({'NODE': stub, 'CAMPAIGN_SETTLE': '0'}, **env)
        return subprocess.run(['bash', os.path.join(HERE, 'campaign.sh'), *args], env=e, capture_output=True, text=True, timeout=60)

    def test_a_desktop_campaign_without_hold_succeeds(self):
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.run_campaign(t, '9222', 'desktop', 'desktop', '2', '3', 'tagd', OUT_ROOT=os.path.join(t, 'raw'))
            self.assertEqual(r.returncode, 0, r.stderr + r.stdout)
            self.assertTrue(os.path.exists(os.path.join(t, 'raw', 'tagd-c2', 'entry-url.private.txt')))

    def test_a_held_phone_campaign_succeeds_and_releases_the_launcher(self):
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.run_campaign(t, '9222', 'portrait', 'portrait', '1', '3', 'tagp', OUT_ROOT=os.path.join(t, 'raw'), HOLD='1')
            self.assertEqual(r.returncode, 0, r.stderr + r.stdout)

    def test_a_failed_capture_fails_the_campaign(self):
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.run_campaign(t, '9222', 'desktop', 'desktop', '1', '3', 'tagf', OUT_ROOT=os.path.join(t, 'raw'), STUB_FAIL='rounds')
            self.assertNotEqual(r.returncode, 0)
            r = self.run_campaign(t, '9222', 'desktop', 'desktop', '1', '3', 'tagl', OUT_ROOT=os.path.join(t, 'raw'), STUB_FAIL='launch')
            self.assertNotEqual(r.returncode, 0)

    def test_the_default_output_is_the_ignored_private_evidence_root(self):
        import subprocess, tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.run_campaign(t, '9222', 'desktop', 'desktop', '1', '1', 'tagx', CAMPAIGN_DRY_RUN='1')
            self.assertEqual(r.returncode, 0, r.stderr)
            out = r.stdout.strip().splitlines()[-1]
            repo = subprocess.check_output(['git', '-C', HERE, 'rev-parse', '--show-toplevel'], text=True).strip()
            self.assertEqual(out, os.path.join(repo, 'research', 'evidence', 'games-craps-rea', 'raw', 'tagx-c1'))
            self.assertEqual(subprocess.run(['git', '-C', repo, 'check-ignore', '-q', os.path.join(out, 'entry-url.private.txt')]).returncode, 0)

    def test_an_unignored_output_inside_the_repo_is_refused(self):
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.run_campaign(t, '9222', 'desktop', 'desktop', '1', '1', 'tagu', OUT_ROOT=os.path.join(BASE, 'raw-test-unignored'))
            self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
            self.assertFalse(os.path.exists(os.path.join(BASE, 'raw-test-unignored')))


def find_node():
    import shutil
    for n in (os.environ.get('NODE'), shutil.which('node'), os.path.expanduser('~/.local/node/bin/node')):
        if n and os.access(n, os.X_OK): return n
    return None


@unittest.skipUnless(find_node(), 'node not found')
class LaunchOutput(unittest.TestCase):
    """launch.mjs refuses to write session-bearing captures where git would track them."""

    def check(self, out):
        import subprocess
        js = f"import {{ assertPrivateOut }} from {json_str(os.path.join(HERE, 'private-out.mjs'))}; assertPrivateOut({json_str(out)}); console.log('ok')"
        return subprocess.run([find_node(), '--input-type=module', '-e', js], capture_output=True, text=True, timeout=30)

    def test_an_unignored_directory_in_the_repo_is_refused(self):
        r = self.check(os.path.join(BASE, 'unignored-out', 'x-c1'))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn('not gitignored', r.stderr)

    def test_the_private_evidence_root_is_accepted(self):
        import subprocess
        repo = subprocess.check_output(['git', '-C', HERE, 'rev-parse', '--show-toplevel'], text=True).strip()
        r = self.check(os.path.join(repo, 'research', 'evidence', 'games-craps-rea', 'raw', 'x-c1'))
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_a_directory_outside_any_repository_is_accepted(self):
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            r = self.check(os.path.join(t, 'x-c1'))
            self.assertEqual(r.returncode, 0, r.stderr)

    def test_a_stray_raw_directory_here_is_ignored(self):
        r = self.check(os.path.join(BASE, 'raw', 'x-c1'))
        self.assertEqual(r.returncode, 0, r.stderr)


class ServedConfig(unittest.TestCase):
    """sanitize_config: the committed served-config extract keeps flags and limits, never identifiers."""

    def test_the_client_address_and_session_identifiers_are_removed(self):
        import sanitize_config
        raw = {'remoteIp': '203.0.113.7', 'limit_field_max': '2500', 'easy_craps': 'true', 'sessionId': 'abc',
               'playerId': 'p1', 'casinoId': 'c1', 'userId': 'u', 'tableName': 'First Person Craps'}
        self.assertEqual(sanitize_config.sanitize(raw),
                         {'limit_field_max': '2500', 'easy_craps': 'true', 'tableName': 'First Person Craps'})

    def test_the_committed_extract_carries_no_address(self):
        import json, re, sanitize_config
        with open(os.path.join(BASE, 'served-game-config.json')) as f: C = json.load(f)
        self.assertNotIn('remoteIp', C)
        self.assertEqual(sanitize_config.sanitize(C), C)
        self.assertFalse([v for v in C.values() if isinstance(v, str) and re.fullmatch(r'\d{1,3}(\.\d{1,3}){3}', v)])


def json_str(s):
    import json
    return json.dumps(s)


if __name__ == '__main__':
    unittest.main()

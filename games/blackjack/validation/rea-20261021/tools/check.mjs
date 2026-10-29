// Browser-free checks of the capture tools (BJ-19 C1, C2, C5): node --test check.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, mkdtempSync, writeFileSync, chmodSync, rmSync, mkdirSync } from 'node:fs';
import { execFileSync, spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import { PROFILES, layoutFor, audioSource, sinkName, bettingAgain, exitStatus } from './lib.mjs';

const here = path.dirname(new URL(import.meta.url).pathname);
const LAYOUT = JSON.parse(readFileSync(path.join(here, 'layout.json'), 'utf8'));

// Scratch directories live outside the repo (BJ_CHECK_TMP, else ~/.cache/edge-bj/check-tmp) and
// are removed when their test ends, so no run leaves fake executables in the tracked tool directory.
const SCRATCH = process.env.BJ_CHECK_TMP || path.join(os.homedir(), '.cache', 'edge-bj', 'check-tmp');
function scratch(t, prefix) {
  mkdirSync(SCRATCH, { recursive: true });
  const dir = mkdtempSync(path.join(SCRATCH, prefix));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test('every advertised profile resolves sc, chip, seats, pp and t213, or is marked unsupported', () => {
  for (const name of Object.keys(PROFILES)) {
    const r = layoutFor(name, LAYOUT);
    assert.ok(r.ok || typeof r.unsupported === 'string', `${name}: ${r.error}`);
  }
});

test('the profiles marked unverified say where their map came from', () => {
  for (const name of Object.keys(PROFILES)) {
    const m = LAYOUT[name];
    if (m && m.unverified !== undefined) assert.equal(typeof m.source, 'string', `${name} needs a source`);
  }
});

test('a missing click map names the missing fields', () => {
  const r = layoutFor('small', { small: { sc: [1024, 768], chip: [1, 2] } });
  assert.equal(r.ok, false);
  assert.deepEqual(r.missing, ['seats', 'pp', 't213']);
});

test('an unsupported or unknown profile exits non-zero before any browser target is created', (t) => {
  const dir = scratch(t, 'bj-check-');
  for (const prof of ['nosuch', ...Object.keys(PROFILES).filter((n) => !layoutFor(n, LAYOUT).ok)]) {
    // CDP_PORT points at a closed port: reaching connect() would fail differently (fetch error).
    const r = spawnSync(process.execPath, [path.join(here, 'session.mjs'), dir, prof, '1'], { env: { ...process.env, CDP_PORT: '1' }, encoding: 'utf8', timeout: 20000 });
    assert.equal(r.status, 2, `${prof}: ${r.stderr}`);
    assert.match(r.stderr, /profile/);
    assert.doesNotMatch(r.stderr, /fetch failed|ECONNREFUSED/);
  }
});

test('Chromium and ffmpeg read one sink variable', (t) => {
  assert.equal(audioSource({}), 'bj_rea_sink.monitor');
  assert.equal(audioSource({ BJ_REA_SINK: 'other' }), 'other.monitor');
  const dir = scratch(t, 'bj-sink-');
  const fake = path.join(dir, 'chromium');
  writeFileSync(fake, '#!/bin/sh\necho "PULSE_SINK=$PULSE_SINK"\n');
  chmodSync(fake, 0o755);
  for (const env of [{}, { BJ_REA_SINK: 'other' }]) {
    const out = execFileSync('bash', [path.join(here, 'start-chrome.sh'), '9', path.join(dir, 'p'), '10', '10'], { env: { PATH: process.env.PATH, CHROMIUM: fake, ...env }, encoding: 'utf8' });
    assert.match(out, new RegExp(`PULSE_SINK=${sinkName(env)}\\b`));
  }
});

test('a timed-out round fails, and a run with a failed round exits non-zero', async () => {
  await assert.rejects(bettingAgain(async () => null, () => true, 10), /betting did not reopen/);
  assert.deepEqual(await bettingAgain(async () => ({ status: 'PLACE YOUR BETS' }), () => true, 10), { status: 'PLACE YOUR BETS' });
  assert.equal(exitStatus([{ round: 1 }, { round: 2, error: 'betting did not reopen' }]), 1);
  assert.equal(exitStatus([{ round: 1 }]), 0);
});

test('campaign.sh propagates the session exit status', (t) => {
  const dir = scratch(t, 'bj-camp-');
  // A fake node that fails like a session with a failed round.
  const fake = path.join(dir, 'node');
  writeFileSync(fake, '#!/bin/sh\necho \'{"r":1}\'\necho done 1 errors 1\nexit 1\n');
  chmodSync(fake, 0o755);
  const r = spawnSync('bash', [path.join(here, 'campaign.sh'), '9', 'wide', 'T', '1'], { env: { PATH: `${dir}:${process.env.PATH}`, RAW: dir, TMPDIR: dir, HOME: dir }, encoding: 'utf8' });
  assert.notEqual(r.status, 0, r.stdout + r.stderr);
});

// Runs last (node:test runs a file's tests in order): no test may leave scratch directories, with
// their fake executable 'node' and 'chromium' scripts, in the tracked tool source directory.
test('the checks leave no scratch directories in the tool source directory', () => {
  const left = readdirSync(here).filter((n) => /^bj-(check|sink|camp)-/.test(n));
  assert.deepEqual(left, []);
});

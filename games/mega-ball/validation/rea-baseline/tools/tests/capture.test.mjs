// MB-26: the capture driver's policies (codex-0bc5e6b4 B1, NB2; codex-a07e6702 B1, B2).
// Run: node --test tools/tests/   (from rea-baseline/; the video test needs ffmpeg and ffprobe)
import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { PROFILES, applyProfile, coverageExit, createResampler, speedConfirmation, startVideo, videoMeta, viewportMismatch } from '../capture-lib.mjs';

// ---- codex-0bc5e6b4 B1: the round driver's own session gets the device profile
test('the small profile is applied in the round session and a leftover desktop window is refused', async () => {
  const sent = [];
  const send = async (method, params, sid) => sent.push({ method, params, sid });
  // the launch session closed; the window is still the launcher's 1440x900
  await applyProfile(send, ['round-page', 'round-frame'], 'small');
  const metrics = sent.filter((m) => m.method === 'Emulation.setDeviceMetricsOverride');
  assert.equal(metrics.length, 1);
  assert.equal(metrics[0].sid, 'round-page');
  assert.deepEqual([metrics[0].params.width, metrics[0].params.height, metrics[0].params.deviceScaleFactor, metrics[0].params.mobile], [1024, 768, 1, false]);
  assert.equal(sent.some((m) => m.method === 'Emulation.setTouchEmulationEnabled'), false, 'no touch on a desktop profile');
  assert.match(viewportMismatch('small', { w: 1440, h: 900, dpr: 1 }), /1440x900.*1024x768/);
  assert.equal(viewportMismatch('small', { w: 1024, h: 768, dpr: 1 }), null);
});

test('a phone profile is mobile with touch on every session', async () => {
  const sent = [];
  await applyProfile(async (method, params, sid) => sent.push({ method, params, sid }), ['p', 'f'], 'portrait');
  const m = sent.find((x) => x.method === 'Emulation.setDeviceMetricsOverride');
  assert.deepEqual([m.params.width, m.params.height, m.params.deviceScaleFactor, m.params.mobile], [PROFILES.portrait.w, PROFILES.portrait.h, PROFILES.portrait.dpr, true]);
  assert.deepEqual(sent.filter((x) => x.method === 'Emulation.setTouchEmulationEnabled').map((x) => x.sid), ['p', 'f']);
});

// ---- codex-a07e6702 B2: the requested rate must be confirmed before a round is played
test('a speed is confirmed only when every indicator shows it', () => {
  assert.equal(speedConfirmation('fast', ['speed-icon-fast'], null).confirmed, true);
  assert.equal(speedConfirmation('fast', ['speed-icon-normal'], null).confirmed, false);
  assert.equal(speedConfirmation('normal', [], ['normal']).confirmed, true);
  assert.equal(speedConfirmation('fast', [], ['normal']).confirmed, false, 'the phone radio stayed on Normal');
  assert.equal(speedConfirmation('fast', ['speed-icon-fast'], ['normal']).confirmed, false, 'indicators disagree');
  assert.equal(speedConfirmation('fast', [], null).confirmed, false, 'no indicator at all');
});

// ---- codex-0bc5e6b4 NB2: incomplete coverage is a failure
test('a run that completed fewer rounds than requested exits nonzero', () => {
  assert.equal(coverageExit([{ round: 1 }, { round: 2 }], 2), 0);
  assert.equal(coverageExit([{ round: 1 }, { round: 2, error: 'timeout result' }], 2), 2);
  assert.equal(coverageExit([], 4), 2);
});

// ---- codex-a07e6702 B1: the video keeps the reference clock
test('variable-interval frames land on a real-time 60 fps timeline', () => {
  const ts = [0, 16.7, 116.7, 150, 400, 1400, 1416.7];
  const r = createResampler(60);
  const copies = ts.map((t) => r.push(t)); // copies of the previous frame written when each arrives
  const last = r.finish();
  const counts = [...copies.slice(1), last];
  // frame i starts at output frame round(ts_i * 60 / 1000)
  const starts = counts.reduce((acc, n, i) => [...acc, acc[i] + n], [0]).slice(0, ts.length);
  assert.deepEqual(starts, ts.map((t) => Math.round((t * 60) / 1000)));
});

const haveFfmpeg = (() => {
  try {
    execFileSync('ffmpeg', ['-version'], { stdio: 'ignore' });
    execFileSync('ffprobe', ['-version'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
})();

test('30 frames over 3 s at 10 fps encode to a 3 s video', { skip: !haveFfmpeg && 'no ffmpeg' }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb26-video-'));
  try {
    execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc=size=160x90:rate=10', '-frames:v', '30', path.join(dir, 'f%02d.jpg')]);
    const file = path.join(dir, 'out.mkv');
    const video = startVideo(file, { codec: 'libx264' });
    for (let i = 1; i <= 30; i++) video.frame(fs.readFileSync(path.join(dir, `f${String(i).padStart(2, '0')}.jpg`)), 5_000 + (i - 1) * 100);
    const summary = await video.close();
    assert.equal(summary.frames, 30);
    assert.deepEqual([summary.starts.length, summary.starts[0], summary.starts[20], summary.starts[29]], [30, 0, 120, 174], 'each source frame\'s first video frame');
    const probe = (entries) => execFileSync('ffprobe', ['-v', 'error', '-count_frames', '-select_streams', 'v:0', '-show_entries', entries, '-of', 'csv=p=0', file], { encoding: 'utf8' }).trim();
    const frames = Number(probe('stream=nb_read_frames'));
    assert.equal(frames, 3 * 60, 'the last frame held for the median interval');
    const duration = Number(probe('format=duration'));
    assert.ok(Math.abs(duration - 3) < 0.05, `duration ${duration}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---- codex-c7492549 B1 (MB-31): the capture's consumers read the encoded timeline
const TOOLS = path.dirname(path.dirname(new URL(import.meta.url).pathname));
const PY = process.env.PY || 'python3';

/** Encodes `ts.length` distinct testsrc frames at the given source timestamps the way rounds.mjs does. */
async function capture(dir, ts) {
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc=size=160x90:rate=10', '-frames:v', String(ts.length), path.join(dir, 'f%03d.jpg')]);
  await encode(dir, ts, ts.map((_, i) => path.join(dir, `f${String(i + 1).padStart(3, '0')}.jpg`)));
}

/** The screencast of JPEG `files` received at source timestamps `ts`, with frames.json and video.json, as rounds.mjs writes them. */
async function encode(dir, ts, files) {
  const video = startVideo(path.join(dir, 'screencast.mkv'), { codec: 'libx264' });
  const scTimes = [];
  ts.forEach((t, i) => {
    scTimes.push({ ts: t, rx: t });
    video.frame(fs.readFileSync(files[i]), t);
  });
  const summary = await video.close();
  fs.writeFileSync(path.join(dir, 'frames.json'), JSON.stringify(scTimes));
  fs.writeFileSync(path.join(dir, 'video.json'), JSON.stringify(videoMeta(summary, scTimes)));
}

const gray = (file) => execFileSync('ffmpeg', ['-v', 'error', '-i', file, '-vf', 'scale=160:90,format=gray', '-f', 'rawvideo', '-'], { maxBuffer: 1 << 20 });
/** The 0-based index of the source JPEG that `png` looks most like. */
function closestSource(dir, png, n) {
  const g = gray(png);
  let best = -1, bestErr = Infinity;
  for (let i = 0; i < n; i++) {
    const s = gray(path.join(dir, `f${String(i + 1).padStart(3, '0')}.jpg`));
    let e = 0;
    for (let k = 0; k < g.length; k++) e += Math.abs(g[k] - s[k]);
    if (e < bestErr) [best, bestErr] = [i, e];
  }
  return best;
}

function grabAt(dir, t, out) {
  const code = `import sys, json; sys.path.insert(0, ${JSON.stringify(TOOLS)}); from grab import grab_at; print(json.dumps(grab_at(${JSON.stringify(dir)}, ${t}, ${JSON.stringify(out)})))`;
  return JSON.parse(execFileSync(PY, ['-I', '-c', code], { encoding: 'utf8' }).trim().split('\n').pop());
}

test('a beat 2 s into a 10 fps capture grabs encoded frame 120, the source frame shown then', { skip: !haveFfmpeg && 'no ffmpeg' }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb31-grab-'));
  try {
    const ts = Array.from({ length: 30 }, (_, i) => 5_000 + i * 100);
    await capture(dir, ts);
    const out = path.join(dir, 'still.png');
    const r = grabAt(dir, 5_000 + 2_000, out);
    assert.equal(r.frame, 120);
    assert.equal(r.dt_ms, 0);
    assert.equal(closestSource(dir, out, ts.length), 20, 'the still shows source frame 20 (+2,000 ms)');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a variable-rate capture grabs the encoded frame where the nearest source frame starts', { skip: !haveFfmpeg && 'no ffmpeg' }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb31-grab-'));
  try {
    // bursts at 60 fps, a 1 s stall, a 5 fps tail
    const ts = [0, 16.7, 33.3, 50, 66.7, 1066.7, 1083.3, 1283.3, 1483.3, 1683.3, 1883.3, 2083.3].map((t) => 9_000 + t);
    await capture(dir, ts);
    const out = path.join(dir, 'still.png');
    // +1,100 ms: nearest source frame is #6 (+1,083.3 ms), which starts at encoded frame round(1083.3 * 0.06) = 65
    let r = grabAt(dir, 9_000 + 1_100, out);
    assert.deepEqual([r.frame, r.dt_ms], [65, -16.7]);
    assert.equal(closestSource(dir, out, ts.length), 6);
    // +1,700 ms: #9 (+1,683.3 ms) at encoded frame 101
    r = grabAt(dir, 9_000 + 1_700, out);
    assert.deepEqual([r.frame, r.dt_ms], [101, -16.7]);
    assert.equal(closestSource(dir, out, ts.length), 9);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---- codex-cd33abea (MB-38 item 3): the still's provenance is the source frame the encoded slot shows
test('two source frames in one 60 fps slot: grab reports the one the video shows, not the replaced one', { skip: !haveFfmpeg && 'no ffmpeg' }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb38-grab-'));
  try {
    // 5,000 and 5,001 ms share encoded slot 0, so only source 1 is shown there; 5,100 starts slot 6
    const ts = [5_000, 5_001, 5_100];
    await capture(dir, ts);
    assert.deepEqual(JSON.parse(fs.readFileSync(path.join(dir, 'video.json'), 'utf8')).starts, [0, 0, 6]);
    const out = path.join(dir, 'still.png');
    const r = grabAt(dir, 5_000, out);
    assert.equal(closestSource(dir, out, ts.length), 1, 'the still shows source 1');
    assert.deepEqual([r.frame, r.source, r.dt_ms], [0, 1, 1], 'and grab names source 1, 1 ms after the beat');
    // the beat nearest the burst's last frame names that frame too
    const r2 = grabAt(dir, 5_002, out);
    assert.deepEqual([r2.frame, r2.source, r2.dt_ms], [0, 1, -1]);
    assert.equal(closestSource(dir, out, ts.length), 1);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

const haveCv2 = (() => {
  try {
    execFileSync(PY, ['-c', 'import cv2, numpy'], { stdio: 'ignore' });
    return haveFfmpeg;
  } catch {
    return false;
  }
})();
const noCv2 = !haveCv2 && `no ffmpeg or no numpy/opencv in ${PY} (set PY to a tools/requirements.txt venv)`;

/**
 * Frames for a desktop capture (720x450: the 1440x900 page at 1/2), still grey except where `rel`
 * marks a camera move, shown as a panning testsrc.
 */
function cameraFrames(dir, rel) {
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'color=c=gray:size=720x450', '-frames:v', '1', path.join(dir, 'still.jpg')]);
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc=size=720x450:rate=30', '-vf', 'scroll=horizontal=0.01', '-frames:v', '60', path.join(dir, 'm%03d.jpg')]);
  let m = 0;
  return rel.map(([, moving]) => (moving ? path.join(dir, `m${String(++m).padStart(3, '0')}.jpg`) : path.join(dir, 'still.jpg')));
}

function session(dir, play) {
  fs.writeFileSync(path.join(dir, 'session.json'), JSON.stringify({ device: 'desktop', rounds: [{ round: 1, play, buy: play - 2_000 }] }));
}

function camera(dir) {
  return JSON.parse(execFileSync(PY, ['-I', path.join(TOOLS, 'camera.py'), dir], { encoding: 'utf8' }).trim());
}

/**
 * One segment from 1,000 ms after PLAY (the move's first frame) to 2,000 ms (the first still frame
 * after it), or one still frame later: the lossy encoder's first still frame after the pan still
 * differs visibly from the next.
 */
function assertMove(dir, stillMs) {
  const segs = camera(dir).segments_start_end_dur_peak;
  assert.equal(segs.length, 1, JSON.stringify(segs));
  const [a, b] = segs[0];
  assert.equal(a, 1_000);
  assert.ok(b >= 2_000 && b <= 2_000 + stillMs, `segment ends at ${b}`);
}

/** Source times (ms after the first frame) and whether the camera moves: still at `still` fps, a move over [2000, 3000) at `move` fps, still after. */
function schedule(still, move) {
  const rel = [];
  for (let t = 0; t < 2_000; t += 1000 / still) rel.push([t, false]);
  for (let t = 2_000; t < 3_000 - 1; t += 1000 / move) rel.push([t, true]);
  for (let t = 3_000; t <= 5_000; t += 1000 / still) rel.push([t, false]);
  return rel.map(([t, mv]) => [Math.round(t * 10) / 10, mv]);
}

test('camera.py times a move on a 10 fps capture on the encoded timeline', { skip: noCv2 }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb31-camera-'));
  try {
    const rel = schedule(10, 10);
    await encode(dir, rel.map(([t]) => 7_000 + t), cameraFrames(dir, rel));
    session(dir, 7_000 + 1_000);
    // the move runs from 2,000 to 3,000 ms into the capture: 1,000 to 2,000 ms after PLAY
    assertMove(dir, 100);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('camera.py times a 30 fps move inside a 5 fps capture on the encoded timeline', { skip: noCv2 }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb31-camera-'));
  try {
    const rel = schedule(5, 30);
    await encode(dir, rel.map(([t]) => 7_000 + t), cameraFrames(dir, rel));
    session(dir, 7_000 + 1_000);
    assertMove(dir, 200);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/** A pre-MB-26 capture: one video frame per source frame and no video.json. */
function legacyCapture(dir, ts, files) {
  const list = files.map((f) => `file '${f}'\nduration 0.0166667`).join('\n');
  fs.writeFileSync(path.join(dir, 'list.txt'), list);
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'concat', '-safe', '0', '-i', path.join(dir, 'list.txt'), '-fps_mode', 'passthrough', '-c:v', 'libx264', '-preset', 'ultrafast', '-y', path.join(dir, 'screencast.mkv')]);
  fs.writeFileSync(path.join(dir, 'frames.json'), JSON.stringify(ts.map((t) => ({ ts: t, rx: t }))));
}

test('a legacy capture without video.json keeps one video frame per source frame', { skip: noCv2 }, async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mb31-legacy-'));
  try {
    const rel = schedule(10, 30);
    const ts = rel.map(([t]) => 7_000 + t);
    const files = cameraFrames(dir, rel);
    legacyCapture(dir, ts, files);
    const n = Number(execFileSync('ffprobe', ['-v', 'error', '-count_frames', '-select_streams', 'v:0', '-show_entries', 'stream=nb_read_frames', '-of', 'csv=p=0', path.join(dir, 'screencast.mkv')], { encoding: 'utf8' }).trim());
    assert.equal(n, ts.length, 'the fixture is one video frame per source frame');
    session(dir, 7_000 + 1_000);
    assertMove(dir, 100);
    const i = rel.findIndex(([t]) => t === 3_000); // the first still frame after the move
    const r = grabAt(dir, 7_000 + 3_010, path.join(dir, 'still.png'));
    assert.deepEqual([r.frame, r.dt_ms], [i, -10]);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

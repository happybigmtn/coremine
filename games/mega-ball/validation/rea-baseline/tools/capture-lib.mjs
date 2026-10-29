// The capture driver's policies (MB-26), shared by launch.mjs and rounds.mjs and tested in
// tests/capture.test.mjs: the device profiles and their application in a CDP session, the viewport
// check, the speed confirmation, the coverage exit code, and the screencast video on a real-time
// timeline. Pure, apart from startVideo's ffmpeg process.
import { spawn } from 'node:child_process';

export const PROFILES = {
  desktop: { w: 1440, h: 900, dpr: 1, mobile: false },
  small: { w: 1024, h: 768, dpr: 1, mobile: false },
  portrait: { w: 390, h: 844, dpr: 3, mobile: true },
  landscape: { w: 844, h: 390, dpr: 3, mobile: true },
};

/** The device's profile; `override` ("WxHxD", the old METRICS) replaces its size. */
export function profileFor(device, override) {
  const p = PROFILES[device];
  if (!p) throw new Error(`unknown device ${device}`);
  if (!override) return p;
  const [w, h, dpr] = override.split('x').map(Number);
  return { ...p, w, h, dpr: dpr || p.dpr };
}

export function metricsFor(p) {
  return {
    width: p.w, height: p.h, deviceScaleFactor: p.dpr, mobile: p.mobile,
    ...(p.mobile ? { screenOrientation: p.w > p.h ? { type: 'landscapePrimary', angle: 90 } : { type: 'portraitPrimary', angle: 0 } } : {}),
  };
}

/**
 * Device metrics end with the CDP session that set them, so the round driver applies its device's
 * profile in its own session (`sessions[0]`, the game page) and touch on every session for a phone.
 */
export async function applyProfile(send, sessions, device, override) {
  const p = profileFor(device, override);
  await send('Emulation.setDeviceMetricsOverride', metricsFor(p), sessions[0]);
  if (p.mobile) for (const sid of new Set(sessions)) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, sid);
  return p;
}

/** Null when the page's measured viewport is the profile's, else why not. */
export function viewportMismatch(device, measured, override) {
  const p = profileFor(device, override);
  if (measured && measured.w === p.w && measured.h === p.h && (!measured.dpr || measured.dpr === p.dpr)) return null;
  const got = measured ? `${measured.w}x${measured.h}${measured.dpr ? ` dpr ${measured.dpr}` : ''}` : 'nothing';
  return `viewport ${got}, expected ${device} ${p.w}x${p.h} dpr ${p.dpr}`;
}

/**
 * The selected rate, read back: the visible speed icons' roles (desktop) and the checked radio ids'
 * suffixes (phones). Confirmed only when at least one indicator exists and every one shows `speed`.
 */
export function speedConfirmation(speed, iconRoles, radios) {
  const seen = [...(iconRoles ?? []).map((r) => r.replace(/^speed-icon-/, '')), ...(radios ?? [])];
  return { confirmed: seen.length > 0 && seen.every((s) => s === speed), seen };
}

/** 0 when every requested round completed without error, else 2 (incomplete coverage). */
export function coverageExit(rounds, n) {
  return rounds.filter((r) => !r.error).length === n ? 0 : 2;
}

/**
 * Places frames with arbitrary timestamps (ms) on a constant `fps` timeline: frame i starts at
 * output frame round((ts_i - ts_0) · fps / 1000). `push(ts)` returns how many copies of the
 * previous frame to write now; `finish()` how many of the last (the median interval's worth).
 */
export function createResampler(fps) {
  let t0 = null;
  let written = 0;
  const intervals = [];
  let prev = null;
  const slot = (t) => Math.round(((t - t0) * fps) / 1000);
  return {
    push(t) {
      if (t0 === null) {
        t0 = prev = t;
        return 0;
      }
      intervals.push(t - prev);
      prev = t;
      const copies = Math.max(0, slot(t) - written);
      written += copies;
      return copies;
    },
    finish() {
      if (t0 === null) return 0;
      const sorted = [...intervals].sort((a, b) => a - b);
      const median = sorted.length ? sorted[Math.floor(sorted.length / 2)] : 1000 / fps;
      const copies = Math.max(1, Math.round((median * fps) / 1000));
      written += copies;
      return copies;
    },
  };
}

/**
 * The screencast as h264 at a constant `fps` in real time: each JPEG is held until the next one's
 * compositor timestamp, so pauses and a low capture rate keep their duration (frames.json still
 * gives each source frame's epoch time; the summary's `starts[i]` is the video frame where source
 * frame i starts, which grab.py and camera.py read from video.json). `codec`: 'libx264' (GPU-less) or NVENC by default.
 */
export function startVideo(file, { fps = 60, codec = process.env.VIDEO_CODEC, spawnImpl = spawn } = {}) {
  const enc = codec === 'libx264' ? ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '26'] : ['-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '26'];
  const ff = spawnImpl('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', String(fps), '-i', '-', ...enc, '-r', String(fps), '-g', '120', '-y', file], { stdio: ['pipe', 'ignore', 'inherit'] });
  const r = createResampler(fps);
  let pending = null;
  let frames = 0;
  let written = 0;
  const starts = []; // the video frame at which each source frame starts
  const write = (buf, n) => {
    for (let i = 0; i < n; i++) ff.stdin.write(buf);
    written += n;
  };
  return {
    frame(buf, tsMs) {
      const copies = r.push(tsMs);
      if (pending) write(pending, copies);
      starts.push(written);
      pending = buf;
      frames++;
    },
    close() {
      if (pending) write(pending, r.finish());
      ff.stdin.end();
      return new Promise((resolve) => ff.on('close', (code) => resolve({ frames, written, fps, code, starts })));
    },
  };
}

/** video.json: the encoder's summary and how source frames (frames.json) map onto the video. */
export function videoMeta(summary, scTimes) {
  return { ...summary, timeline: 'real time: source frame i (frames.json[i]) starts at video frame starts[i] = round((ts_i - ts_0) * fps / 1000) and is held until the next; the last for the median interval; video frame n shows time firstTs + n * 1000 / fps', firstTs: scTimes[0]?.ts ?? null };
}

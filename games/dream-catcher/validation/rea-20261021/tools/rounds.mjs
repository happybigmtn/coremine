// node rounds.mjs OUTDIR DEVICE SPEED N [--no-video]
// Dream Catcher REA campaign (adapted from CM-36's rounds.mjs). Plays N timed rounds of the public demo at
// SPEED (fast|normal|slow; "slow" is the reference's Relax) and records every input with its epoch time,
// the read-only DOM observer log (observer.js) with every rAF frame time, a CDP screencast piped into
// h264 (frame i's epoch time is frames.json[i]) and, with AUDIO_SINK, the instance's own null-sink audio.
// It never mutates game state, timers, RNG or responses. Books: 0.10 on each of the six spots (every number
// pays one spot, so number outcomes always show YOU WIN) and, every third round, 0.10 on 40 only (mostly a
// loss). A round whose previous book equals the wanted book uses REBET (exercising the rebet path).
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

const [out, device, speed, nStr, ...flags] = process.argv.slice(2);
const TOUCH = device !== 'desktop' && device !== 'small';
const SC = { desktop: { w: 1440, h: 900 }, small: { w: 1024, h: 768 }, portrait: { w: 390, h: 844 }, landscape: { w: 844, h: 390 } }[device];
const N = +nStr; const VIDEO = !flags.includes('--no-video');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.bottom>0&&r.top<innerHeight});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const tapRole = async (role, label) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); const e = note(label || 'role:' + role, { x: Math.round(p[0]), y: Math.round(p[1]) }); await mouse(c, G.s, p[0], p[1], { touch: TOUCH }); return e; };

await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__dc.state()');
const drain = async () => { const d = await G.ev('window.__dc.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };

// wake the betting view and dismiss the demo toast if present
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 700, y: 300 }, G.s);
await sleep(1500);
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return !!f&&!!s&&f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
const scrollTap = async (sel, label) => { G.off = await G.offset(); const p = await G.ev(`(()=>{const e=document.querySelector('${sel}');if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`); if (!p) return false; await sleep(400); const q = await G.ev(`(()=>{const r=document.querySelector('${sel}').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`); note(label, { x: Math.round(q[0] + G.off.x), y: Math.round(q[1] + G.off.y) }); await mouse(c, G.s, q[0] + G.off.x, q[1] + G.off.y, { touch: TOUCH }); return true; };
const muteMusic = async () => {
  if (await roleXY('tab-settings.sound')) { await tapRole('tab-settings.sound'); await sleep(700); }
  if (await musicMuted() === false) { await scrollTap('[data-role=music-sound-control] [data-role=mute-toggle]', 'music-mute'); await sleep(700); }
  note('music-muted', { muted: await musicMuted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
};
const curSpeed = () => G.ev(`[...document.querySelectorAll('[data-role^=speed-icon]')].filter(e=>e.getBoundingClientRect().width>0).map(e=>e.dataset.role).join(',')`);
if (await roleXY('dropdown-button')) {
  // desktop: Settings window for the music bus, the bottom-right speed menu for the Playback Rate
  if (process.env.MUTE_MUSIC) { await tapRole('settings-button'); await sleep(1100); await muteMusic(); await tapRole('window-settings_close'); await sleep(900); }
  await tapRole('dropdown-button'); await sleep(800);
  await tapRole(speed); await sleep(1200);
} else {
  // phone: the speed button opens the Settings sheet; Music and the speed radios are inside it
  for (let k = 0; k < 4 && !(await roleXY('drawer-card')); k++) { await tapRole('speed-mode-button'); await sleep(1500); }
  if (process.env.MUTE_MUSIC) await muteMusic();
  const checked = () => G.ev(`[...document.querySelectorAll('input[type=radio]')].filter(e=>e.checked).map(e=>e.id||e.value).join(',')`);
  for (let k = 0; k < 4 && !(await checked()).endsWith(speed); k++) { await sleep(800); await scrollTap(`[data-role=role-${speed}]`, 'speed-option-' + speed); await sleep(1000); }
  note('speed-radio', { checked: await checked() });
  for (let k = 0; k < 4 && (await roleXY('drawer-card')); k++) { if (await roleXY('drawer-close-button')) await tapRole('drawer-close-button'); await sleep(1300); }
}
const speedIcon = await curSpeed();
note('speed-set', { speed, speedIcon });
if (!speedIcon.includes(speed)) console.log('WARN speed not confirmed', speedIcon);
await screenshot(c, G.s, path.join(out, 'start.png'), fs);

let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
let ff = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'copy', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  // JPEG frames are remuxed, not re-encoded: NVENC sessions on the shared GPU ran out of memory (2026-10-21)
  ff.stdin.on('error', e => console.log('WARN screencast pipe', e.code));
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), w: m.params.metadata.deviceWidth, h: m.params.metadata.deviceHeight });
      ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 70, maxWidth: SC.w, maxHeight: SC.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const booked = (s) => /^total bet$/i.test(s.totalTitle || '') && money(s.total) > 0;
const ALL = ['01', '02', '05', '10', '20', '40'];
let prevBook = null;
for (let r = 1; r <= N; r++) {
  const want = r % 3 === 0 ? ['40'] : ALL;
  const rec = { round: r, speed, device, want: want.join(',') };
  try {
    let s = await st();
    if (s.spin === 'REBET' && prevBook === want.join(',')) { rec.rebet = (await tapRole('spin-button', 'rebet')).t; await sleep(900); s = await st(); }
    if (!booked(s)) {
      await tapRole('chip', 'chip-0.10'); await sleep(400);
      for (const b of want) { await tapRole('bet-spot-' + b, 'bet-' + b); await sleep(380); }
      await sleep(400); s = await st();
    }
    rec.book = s.total; rec.balanceBefore = s.balance;
    if (!booked(s)) throw new Error('no book placed');
    await sleep(1000);
    rec.spin = (await tapRole('spin-button', 'spin')).t;
    prevBook = want.join(',');
    await waitFor(x => (x.spin !== 'SPIN' && x.spin !== 'REBET') || !/spin-button=/.test(x.hot || '') || /LAST WIN/.test(x.totalTitle || ''), 8000, 'spin-accepted');
    await waitFor(x => x.spin === 'REBET', 120000, 'rebet-label');
    rec.rebetSeenBy = epoch();
    // settled when no win message has been visible for 1.5 s
    let quietSince = null; const t0 = Date.now();
    while (Date.now() - t0 < 20000) { const x = await st(); const msg = /winning-message/.test(x.hot || ''); if (msg) { rec.win = (x.hot.match(/winning-message-content-container=([^@|]*)/) || [])[1]; quietSince = null; } else if (quietSince === null) quietSince = Date.now(); else if (Date.now() - quietSince > 1500) break; await sleep(60); }
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.recent = s2.recent; rec.totalAfter = s2.total; rec.totalTitleAfter = s2.totalTitle;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session.*expired/i.test(document.body.innerText)`).catch(() => null); await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, want: rec.want, book: rec.book, recent: rec.recent, win: rec.win, err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, speed, N, inputs, rounds, obsLog, frameTimes }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

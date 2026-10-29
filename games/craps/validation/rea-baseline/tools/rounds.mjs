// node rounds.mjs OUTDIR DEVICE N [--no-video]
// Plays N timed rolls of the public First Person Craps demo on DEVICE (a key of LAYOUT) and records:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - a CDP screencast piped into h264 (frame i's epoch time is frames.json[i]),
//  - optional audio from the instance's own null-sink monitor (env AUDIO_SINK), wall-clock stamped.
// It never mutates game state, timers, RNG or responses. Book: $0.50 Field every roll (one-roll bet,
// resolves every roll: wins and losses both occur) plus $0.50 Pass Line whenever the puck is OFF
// (multi-roll contract: come-out, point established, point made or seven-out).
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
import { assertPrivateOut } from './private-out.mjs';

// Targets in CSS px of the game page (desktop) or of the game frame (frame: true), measured from this
// campaign's own betting-view stills. puckOff: a point that shows the black OFF puck when the point is off.
export const LAYOUT = {
  desktop: { chip: [528, 828], pass: [478, 680], field: [675, 535], puckOff: [1013, 210], idle: [700, 300], touch: false, sc: { w: 1440, h: 900 } },
  small: null, portrait: null, landscape: null,
};
try { Object.assign(LAYOUT, JSON.parse(await fs.readFile(new URL('./layouts.json', import.meta.url), 'utf8'))); } catch {}

const [out, device, nStr, ...flags] = process.argv.slice(2);
const L = LAYOUT[device]; if (!L) throw new Error('unknown device ' + device);
const N = +nStr; const VIDEO = !flags.includes('--no-video');
assertPrivateOut(out); // screencast, audio and the observer log of a live demo session
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const M = (p) => L.frame ? [p[0] + G.off.x, p[1] + G.off.y] : p;
const tap = async (label, p, o = {}) => { const [x, y] = M(p); const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch, ...o }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.top<innerHeight&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const tapRole = async (role) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); const e = note('role:' + role, { x: p[0], y: p[1] }); await mouse(c, G.s, p[0], p[1], { touch: L.touch }); return e; };

await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__crx.state()');
const drain = async () => { const d = await G.ev('window.__crx.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };
const opOf = (v) => v ? +v.split('@')[0] : 0;
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;

// wake the betting view (an idle tour starts after 10 s without input)
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: L.idle[0], y: L.idle[1] }, G.s);
await sleep(3000);
// optional: mute only the Music bus in the reference's own Settings window, so effects can be timed
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return !!f&&!!s&&f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
if (process.env.MUTE_MUSIC) {
  await sleep(3000);
  if (await roleXY('settings-button')) await tapRole('settings-button');
  else {
    for (let k = 0; k < 5 && !(await roleXY('menu-button-settings')); k++) { await tapRole('menu-button'); await sleep(1800); }
    await tapRole('menu-button-settings');
  }
  await sleep(1300);
  if (await musicMuted() === false) {
    G.off = await G.offset();
    const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const e=c.querySelector('[data-role=mute-toggle]')||c.querySelector('[data-role=speaker]');e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    note('music-mute', { x: p[0] + G.off.x, y: p[1] + G.off.y }); await mouse(c, G.s, p[0] + G.off.x, p[1] + G.off.y, { touch: L.touch }); await sleep(700);
  }
  note('music-muted', { muted: await musicMuted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
  if (await roleXY('window-settings_close')) await tapRole('window-settings_close'); else if (await roleXY('drawer-close-button')) await tapRole('drawer-close-button');
  await sleep(1000);
}
await screenshot(c, G.s, path.join(out, 'start.png'), fs);

let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
let ff = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', ...(process.env.ENC === 'nvenc' ? ['-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '26'] : ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '28', '-bf', '0', '-threads', '2']), '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), w: m.params.metadata.deviceWidth, h: m.params.metadata.deviceHeight });
      ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 70, maxWidth: L.sc.w, maxHeight: L.sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
// point tracker: null = puck OFF, a number = puck ON at that point, 'unknown' = not yet known (a fresh
// demo can start with the puck ON). While unknown, the Pass Line is attempted; a refused placement
// (total unchanged) means the puck is ON.
let point = process.env.START_POINT ? (process.env.START_POINT === 'off' ? null : +process.env.START_POINT) : 'unknown';
note('start-point', { point });
for (let r = 1; r <= N; r++) {
  const rec = { round: r, device, pointBefore: point };
  try {
    const s0 = await waitFor(x => opOf(x['op:spin-button']) >= 0.95 && x.spinLabel === 'ROLL' && !x.win, 40000, 'bets-open');
    await sleep(500 + Math.round(Math.random() * 300));
    if (r === 1 || inputs.filter(i => i.label === 'chip-0.50').length === 0) { await tap('chip-0.50', L.chip); await sleep(400); }
    let wasOff = point === null;
    if (point === null || point === 'unknown') {
      const before = money((await st()).total);
      await tap('bet-pass', L.pass); await sleep(600);
      const after = money((await st()).total);
      if (point === 'unknown') { wasOff = after > before; rec.passProbe = { before, after }; }
    }
    await tap('bet-field', L.field); await sleep(500);
    let s = await st();
    rec.book = s.total; rec.balanceBefore = s.balance; rec.recentBefore = s.recent;
    await sleep(700);
    rec.commit = (await tapRole('spin-button')).t;
    const sr = await waitFor(x => x.recent !== rec.recentBefore || !!x.win, 30000, 'result');
    rec.resultSeenBy = epoch(); rec.win = sr.win; rec.recent = sr.recent;
    const total = +((sr.win || '').match(/^\d+/) || [NaN])[0] || +sr.recent.split(' ')[0];
    rec.total = total;
    if (wasOff) { if ([4, 5, 6, 8, 9, 10].includes(total)) point = total; else point = null; }
    else if (total === 7 || total === point) point = null;
    rec.pointAfter = point;
    await waitFor(x => !x.win, 30000, 'message-gone');
    rec.messageGoneBy = epoch();
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.totalBetAfter = s2.total;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session has expired/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, total: rec.total, point: rec.pointAfter, win: rec.win && rec.win.slice(0, 40), err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
// Keep recording through the final roll's camera return (betting.animateFrom.rollResult, 1.5 s, starts
// around bets open): stopping when the message clears cut that move off, and analyse.py would then flag it.
if (VIDEO) { await waitFor(x => opOf(x['op:spin-button']) >= 0.95 && !x.win, 15000, 'final-bets-open').catch(() => {}); await sleep(2500); }
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await G.ev('window.__crx.stop()');
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, N, layout: L, inputs, rounds, obsLog, frameTimes }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

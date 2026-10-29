// node rounds.mjs OUTDIR DEVICE N [--no-video] [--book=dt|dtt|d]
// Dragon Tiger REA timed rounds (adapted from CM-36's rounds.mjs). Plays N rounds of the public demo on
// DEVICE (a key of LAYOUT) and records: every input with its epoch time and page coordinates; the
// read-only DOM observer log (observer.js) and every rAF frame time; a 60 fps CDP screencast piped into
// h264 (frame i's epoch time is frames.json[i]); optional audio from AUDIO_SINK's monitor.
// It never mutates game state, timers, RNG or responses. Default book: $1 Dragon, $1 Tiger, $1 Tie, so
// every round has a winner tile and ties pay; later rounds use REBET (the DEAL button relabelled).
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
import { emulate } from './cdp.mjs';

// Targets in game-frame CSS px (the page adds the frame offset), measured from this campaign's stills.
export const LAYOUT = {
  desktop: { chip: [625, 757], bets: { dragon: [380, 575], tiger: [1060, 575], tie: [720, 500], suited: [720, 575] }, touch: false, sc: { w: 1440, h: 900 } },
};
const [out, device, nStr, ...flags] = process.argv.slice(2);
let L = LAYOUT[device];
if (process.env.LAYOUT_JSON) L = JSON.parse(await fs.readFile(process.env.LAYOUT_JSON, 'utf8'))[device];
if (!L) throw new Error('unknown device ' + device);
const N = +nStr; const VIDEO = !flags.includes('--no-video');
const BOOK = (flags.find(f => f.startsWith('--book=')) || '--book=dtt').slice(7);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await emulate(c, [G.s], process.env.EMU || '');
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
// Phone layouts give targets as fractions of the live canvas (fx, fy) and the chip tray as an offset
// from the canvas bottom, because the wrapper's CLOSE GAME bar comes and goes and resizes the frame.
const canvasRect = () => G.ev(`(()=>{const c=document.querySelector('canvas');const r=c.getBoundingClientRect();return [r.x,r.y,r.width,r.height]})()`);
const P = async (xy, abs = false) => {
  G.off = await G.offset(); let [x, y] = xy;
  if (L.frac && !abs) { const [cx, cy, cw, ch] = await canvasRect(); if (xy.length === 3) { x = cx + x * cw; y = cy + ch - xy[2]; } else { x = cx + x * cw; y = cy + y * ch; } }
  return [x + G.off.x, y + G.off.y];
};
const tap = async (label, xy, abs = false) => { const [x, y] = await P(xy, abs); const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
const tapRole = async (role) => { const p = await roleXY(role); if (!p) throw new Error('no role ' + role); return tap('role:' + role, p, true); };

await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__dtrea.state()');
const drain = async () => { const d = await G.ev('window.__dtrea.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(30); } throw new Error('timeout ' + label); };
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 700, y: 120 }, G.s).catch(() => {});
await sleep(1500);
// optional: mute only the music bus through the reference's own Settings, so effects and voice can be timed
if (process.env.MUTE_MUSIC) {
  const muted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
  const desk = !!(await roleXY('settings-button'));
  if (desk) await tapRole('settings-button'); else {  // the first tap after a launch can be eaten by an onboarding bubble: retry the menu
    for (let k = 0; k < 5 && !(await roleXY('menu-button-settings')); k++) { await tapRole('menu-button'); await sleep(1500); }
    await tapRole('menu-button-settings');
  }
  await sleep(1200);
  if (await muted() === false) { const p = await G.ev(`(()=>{const e=document.querySelector('[data-role=music-sound-control] [data-role=mute-toggle]');const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`); await tap('music-mute', p, true); await sleep(700); }
  note('music-muted', { muted: await muted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
  if (desk) await tapRole('settings-button'); else await tapRole('drawer-close-button');
  await sleep(900);
}
await screenshot(c, G.s, path.join(out, 'start.png'), fs);

let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
let ff = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '24', '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), w: m.params.metadata.deviceWidth, h: m.params.metadata.deviceHeight });
      ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: L.sc.w, maxHeight: L.sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const booked = (s) => /^TOTALBET$/i.test((s.totalTitle || '').replace(/\s/g, '')) && money(s.total) > 0;
const dealReady = (s) => /^(DEAL|REBET)$/.test(s.deal || '') && (s['op:spin-button'] || '').startsWith('1.00');
await waitFor(dealReady, 40000, 'idle-before-start');
const FREE = flags.includes('--free');
for (let r = 1; r <= N && FREE; r++) {  // free hands: the +1 control deals a hand with no bet (speed ratio 2)
  const rec = { round: r, device, free: true };
  try {
    const s0 = await st(); rec.countBefore = s0.count;
    rec.deal = (await tapRole('play-free-game-button')).t;
    await waitFor(x => x.count !== s0.count, 30000, 'count');
    rec.countSeenBy = epoch(); await sleep(2500);
    const s2 = await st(); rec.countAfter = s2.count; rec.balanceAfter = s2.balance;
  } catch (e) { rec.error = e.message; await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {}); }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, free: true, count: rec.countAfter, err: rec.error }));
  if (rec.error && rounds.filter(x => x.error).length > 2) break;
}
for (let r = 1; r <= N && !FREE; r++) {
  const rec = { round: r, device, book: BOOK };
  try {
    let s = await st();
    if (!booked(s)) {
      if (r > 1 && s.deal === 'REBET') { await tapRole('spin-button'); rec.rebet = true; await sleep(900); s = await st(); }
      if (!booked(s)) {
        await tap('chip-1', L.chip); await sleep(400);
        const spots = BOOK === 'dtt' ? ['dragon', 'tiger', 'tie'] : BOOK === 'dt' ? ['dragon', 'tiger'] : ['dragon'];
        for (const name of spots) { await tap('bet-' + name, L.bets[name]); await sleep(450); }
        await sleep(400); s = await st();
      }
    }
    rec.total = s.total; rec.balanceBefore = s.balance; rec.countBefore = s.count;
    if (!booked(s)) throw new Error('no book placed');
    await sleep(1200);
    rec.deal = (await tapRole('spin-button')).t;
    const s1 = await waitFor(x => x['op:game-result'] && x['op:game-result'] !== null, 30000, 'result');
    rec.resultSeenBy = epoch();
    await waitFor(x => dealReady(x) && x.deal === 'REBET', 30000, 'rebet');
    rec.rebetSeenBy = epoch();
    await sleep(1500);
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.countAfter = s2.count; rec.totalTitleAfter = s2.totalTitle; rec.lastWin = s2.total;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session has expired/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, total: rec.total, before: rec.balanceBefore, after: rec.balanceAfter, lastWin: rec.lastWin, err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, N, layout: L, inputs, rounds, obsLog, frameTimes }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

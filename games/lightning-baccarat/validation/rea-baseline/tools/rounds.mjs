// node rounds.mjs OUTDIR DEVICE N [--no-video]
// Plays N timed rounds of the public Lightning Baccarat demo on DEVICE (a key of LAYOUT) and records:
//  - every input with its epoch time and page coordinates (attributable companion driver),
//  - the read-only observer log (observer.js: DOM roles, wallet, camera pose, live meshes) and rAF frame times,
//  - a CDP screencast piped into h264 (frame i's compositor time is frames.json[i]),
//  - optionally the instance's own null-sink audio (AUDIO_SINK), wall-clock stamped.
// It never mutates game state, timers, RNG or responses. Book: the $1 chip on all five spots
// (Player, Banker, Tie, Player Pair, Banker Pair; each with the 20% fee) in round 1, REBET afterwards.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

// Page CSS px, measured from this campaign's own betting-view stills (wrapper bar 45 px included).
export const LAYOUT = {
  desktop: { chip: [540, 742], spots: [['player', 505, 615], ['banker', 935, 615], ['tie', 720, 645], ['ppair', 578, 512], ['bpair', 860, 512]], deal: [720, 826], idle: [700, 300], touch: false, sc: { w: 1440, h: 900 } },
};
const [out, device, nStr, ...flags] = process.argv.slice(2);
const L = LAYOUT[device] || JSON.parse(process.env.LAYOUT_JSON || 'null'); if (!L) throw new Error('unknown device ' + device);
const N = +nStr; const VIDEO = !flags.includes('--no-video');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const tap = async (label, [x, y]) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch }); return e; };
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__lb.state()');
const drain = async () => { const d = await G.ev('window.__lb.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const hudUp = (s) => s.roles.includes('spin-button');

await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: L.idle[0], y: L.idle[1] }, G.s);
await sleep(2500);
// optional: mute only the Music bus in the reference's own Settings, so effect onsets can be timed
const roleXY = async (sel) => { const off = await G.offset(); const p = await G.ev(`(()=>{const e=[...document.querySelectorAll('${sel}')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`); return p && [p[0] + off.x, p[1] + off.y]; };
if (process.env.MUTE_MUSIC) {
  const sb = await roleXY('[data-role=settings-button]');
  if (sb) {
    await tap('settings', sb); await sleep(1200);
    const fillW = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const f=c&&c.querySelector('[data-role=fill]');return f?f.getBoundingClientRect().width:null})()`);
    note('music-fill-before', { w: await fillW() });
    const mt = await roleXY('[data-role=music-sound-control] [data-role=mute-toggle]');
    if (mt) { await tap('music-mute', mt); await sleep(700); }
    note('music-fill-after', { w: await fillW() });
    await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
    const cl = await roleXY('[data-role=window-settings_close]'); if (cl) { await tap('settings-close', cl); await sleep(800); }
  }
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
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch() });
      ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: L.sc.w, maxHeight: L.sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
await waitFor(hudUp, 40000, 'hud-before-start');
for (let r = 1; r <= N; r++) {
  const rec = { round: r, device };
  try {
    let s = await st();
    if (money(s.total) === 0 || s.deal !== 'DEAL') {
      if (s.deal === 'REBET') { await tap('rebet', L.deal); await sleep(900); s = await st(); }
      if (s.deal !== 'DEAL' || !(money(s.total) > 0)) {
        await tap('chip-1', L.chip); await sleep(400);
        for (const [name, x, y] of L.spots) { await tap('bet-' + name, [x, y]); await sleep(450); }
        await sleep(400); s = await st();
      }
    }
    rec.book = s.total; rec.balanceBefore = s.balance;
    if (!(money(s.total) > 0) || s.deal !== 'DEAL') throw new Error('no book placed ' + JSON.stringify([s.total, s.deal]));
    await sleep(700);
    rec.commit = (await tap('deal', L.deal)).t;
    await waitFor(x => !hudUp(x), 8000, 'hud-out');
    const sr = await waitFor(x => hudUp(x) && x.deal === 'REBET', 60000, 'bets-open');
    rec.betsOpenSeenBy = epoch();
    await sleep(1500);
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.lastWin = s2.total;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|expired|disconnected/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, before: rec.balanceBefore, after: rec.balanceAfter, err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain(); await G.ev('window.__lb.stop()').catch(() => {});
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, N, layout: L, inputs, rounds, obsLog, frameTimes }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

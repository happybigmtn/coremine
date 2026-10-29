// node rounds.mjs OUTDIR DEVICE MODE N [--no-video]
// Plays N timed rounds of the public First Person Baccarat demo and records:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - a CDP screencast piped into h264 (frame i's compositor epoch time is frames.json[i]),
//  - the game's websocket frames (private; they carry session identifiers) for cards and outcomes,
//  - optionally the instance's own null-sink audio (AUDIO_SINK), wall-clock stamped.
// MODE paid: $1 on PLAYER (first round: chip key "1" then the PLAYER spot; later rounds REBET then DEAL).
// MODE free: the "+1" free-hand control (no stake). It never mutates game state, timers, RNG or responses.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

export const LAYOUT = {
  desktop: { player: [414, 580], touch: false, sc: { w: 1440, h: 900 } },
  small: { player: [295, 495], touch: false, sc: { w: 1024, h: 768 } },
  portrait: { player: null, touch: true, sc: { w: 780, h: 1688 } },
  landscape: { player: null, touch: true, sc: { w: 1688, h: 780 } },
};
const [out, device, mode, nStr, ...flags] = process.argv.slice(2);
const L = LAYOUT[device]; const N = +nStr; const VIDEO = !flags.includes('--no-video');
if (process.env.MOUSE) L.touch = false;
if (process.env.PLAYER_XY) L.player = process.env.PLAYER_XY.split(',').map(Number);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = []; const ws = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const tap = async (label, [x, y], o = {}) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch, ...o }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.top<innerHeight});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const tapRole = async (role, o = {}) => { const p = await roleXY(role); if (!p) throw new Error('no role ' + role); return tap('role:' + role, p, o); };
const key = async (k) => { note('key', { k }); const code = /^[0-9]$/.test(k) ? 'Digit' + k : k === ' ' ? 'Space' : k; const vk = k === ' ' ? 32 : /^[0-9]$/.test(k) ? 48 + +k : 0;
  await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, windowsVirtualKeyCode: vk, text: k.length === 1 ? k : undefined }, G.s);
  await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk }, G.s); };

c.on(m => { if (m.sessionId === G.s && (m.method === 'Network.webSocketFrameReceived' || m.method === 'Network.webSocketFrameSent')) ws.push([epoch(), m.method.endsWith('Sent') ? 'out' : 'in', m.params.response.payloadData]); });
await c.send('Network.enable', {}, G.s);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__bac.state()');
const drain = async () => { const d = await G.ev('window.__bac.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };
const visible = (s, role) => (s.roles || '').split(',').includes(role);
const opAt = (s, role) => { const v = s['w:' + role]; return v ? +v.split('@')[0] : 0; };
const money = (x) => x ? +x.replace(/[^0-9.]/g, '') : NaN;
const okXY = () => G.ev(`(()=>{const b=[...document.querySelectorAll('button,[role=button],[data-role]')].find(e=>/^OK$/i.test((e.innerText||'').trim())&&e.getBoundingClientRect().width>0&&e.children.length<3);if(!b)return null;const r=b.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2,b.dataset.role||b.tagName]})()`);
const resumeIfPaused = async () => { const ok = await okXY(); if (ok) { await screenshot(c, G.s, path.join(out, `modal-${Date.now()}.png`), fs); await tap('dismiss-modal:' + ok[2], [ok[0] + G.off.x, ok[1] + G.off.y]); await sleep(1200); return true; } const s = await st(); if (s['w:inactivity-message-wrapper'] || s['w:inactivity-message-clickable']) { await tap('resume-inactivity', [720 + G.off.x, 420 + G.off.y]); await sleep(1500); return true; } return false; };
const waitOpen = async (ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (betsOpen(s)) return s; await resumeIfPaused(); await sleep(60); } throw new Error('timeout ' + label); };

await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 700, y: 300 }, G.s);
await sleep(1500); await resumeIfPaused();
await screenshot(c, G.s, path.join(out, 'start.png'), fs);
let fa = null;
if (process.env.AUDIO_SINK) { fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] }); note('audio-start', { sink: process.env.AUDIO_SINK }); }
let ff = null; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '24', '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => { if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) { c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {}); scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch() }); ff.stdin.write(Buffer.from(m.params.data, 'base64')); } });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 70, maxWidth: L.sc.w, maxHeight: L.sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
var betsOpen = (s) => visible(s, 'spin-button') && opAt(s, 'undo-button') >= 0.99 && /^(DEAL|REBET)$/.test(s.button || '');
for (let r = 1; r <= N; r++) {
  const rec = { round: r, mode, device };
  try {
    await resumeIfPaused();
    await waitOpen(30000, 'bets-open'); await resumeIfPaused();
    let s = await st();
    if (mode === 'paid') {
      if (r === 1 || !/REBET/.test(s.button)) {
        if (money(s.total) === 1 && /TOTAL BET/i.test(s.totalTitle)) { /* already booked */ } else {
          if (money(s.total) > 0 && /TOTAL BET/i.test(s.totalTitle)) { await tapRole('undo-button', { hold: 3500 }); await sleep(900); }
          if (process.env.CHIP_XY) { const [cx, cy] = process.env.CHIP_XY.split(',').map(Number); await tap('chip-1', [cx + G.off.x, cy + G.off.y]); } else await key('1');
          await sleep(500);
          await tap('bet-player', [L.player[0] + G.off.x, L.player[1] + G.off.y]); await sleep(700);
        }
      } else { await tapRole('spin-button'); await sleep(900); }
      s = await st();
      if (!(money(s.total) === 1 && /TOTAL BET/i.test(s.totalTitle) && s.button === 'DEAL')) throw new Error('book not $1: ' + s.total + ' ' + s.totalTitle + ' ' + s.button);
      rec.book = s.total; rec.balanceBefore = s.balance;
      await sleep(800);
      rec.commit = (await tapRole('spin-button')).t; rec.commitKind = 'deal';
    } else {
      rec.balanceBefore = s.balance;
      rec.commit = (await tapRole('play-free-game-button')).t; rec.commitKind = 'free';
    }
    const sb = await waitFor(x => !!x['w:game-result-winner'], 40000, 'winner');
    rec.winnerSeenBy = epoch(); rec.winner = sb['w:game-result-winner'].split('|')[1]; rec.winMessage = (sb['w:winning-message'] || '').split('|')[1] || null;
    await sleep(300); const s1 = await st(); rec.winMessage = rec.winMessage || ((s1['w:winning-message'] || '').split('|')[1] || null);
    await waitFor(x => !x['w:game-result-winner'], 30000, 'winner-gone');
    await waitOpen(30000, 'bets-open-after');
    rec.betsOpenBy = epoch();
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.totalAfter = s2.total; rec.totalTitleAfter = s2.totalTitle; rec.buttonAfter = s2.button;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session has expired/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, winner: rec.winner, msg: rec.winMessage, bal: rec.balanceAfter, err: rec.error }));
  if (rec.expired || rounds.filter(x => x.error).length > 3) break;
  await sleep(1500 + Math.random() * 1500);
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, mode, N, layout: L, off: G.off, inputs, rounds, obsLog, frameTimes }));
await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
await fs.writeFile(path.join(out, 'ws.private.json'), JSON.stringify(ws));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', scTimes.length, 'ws', ws.length);
c.close(); process.exit(0);

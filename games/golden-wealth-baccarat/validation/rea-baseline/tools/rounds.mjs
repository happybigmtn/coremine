// node rounds.mjs OUTDIR DEVICE N [--no-video]
// Golden Wealth Baccarat timed rounds (adapted from CM-36's rounds.mjs). Plays N rounds of the public demo on DEVICE
// and records, read-only with respect to the game:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - websocket frames, redacted (JWT/long ids removed): PlayGame, GameResult, balanceUpdated and the client's own
//    CLIENT_* log events (their types, actions and times; userAgent and ids dropped),
//  - a 60 fps CDP screencast piped into h264 (frame i's epoch time is frames.json[i]),
//  - optional audio from the instance's own null sink (AUDIO_SINK).
// Book: 1 on Player + 1 on Banker (each debits 1.20 with the 20% fee); later rounds use REBET then DEAL.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

// Canvas targets in CSS px of the game page, from this campaign's own betting-view stills; 'frame' = game-frame coords.
export const LAYOUT = {
  desktop: { wake: [60, 420], bets: [['player', 490, 555], ['banker', 948, 555]], touch: false, sc: { w: 1440, h: 900 } },
  small: { wake: [40, 330], bets: [['player', 349, 470], ['banker', 675, 470]], touch: false, sc: { w: 1024, h: 768 } },
  portrait: { wake: [360, 770], bets: [['player', 89, 500], ['banker', 300, 500]], touch: true, sc: { w: 780, h: 1688 } },
  landscape: { wake: [40, 240], bets: [['player', 330, 196], ['banker', 505, 196]], touch: true, sc: { w: 1688, h: 780 } },
};
const [out, device, nStr, ...flags] = process.argv.slice(2);
const L = { ...LAYOUT[device] }; if (!LAYOUT[device]) throw new Error('unknown device ' + device);
if (process.env.BETS) L.bets = JSON.parse(process.env.BETS);
if (process.env.WAKE) L.wake = JSON.parse(process.env.WAKE);
const N = +nStr; const VIDEO = !flags.includes('--no-video');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = []; const ws = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const red = s => s.replace(/eyJ[\w-]+\.[\w-]+\.[\w-]+/g, '<jwt>').replace(/[A-Za-z0-9+/=_-]{40,}/g, '<long>');
c.on(m => {
  if (m.method !== 'Network.webSocketFrameSent' && m.method !== 'Network.webSocketFrameReceived') return;
  const p = m.params.response.payloadData; if (typeof p !== 'string' || /metrics\.p[io]ng/.test(p)) return;
  let j; try { j = JSON.parse(p); } catch { return; }
  const pl = j.payload || {}; const t = epoch(); const dir = m.method.endsWith('Sent') ? 'sent' : 'recv';
  if (pl.log) { const v = pl.log.value || {}; ws.push({ t, dir, type: pl.log.type, action: v.action, buttonName: v.buttonName, bets: v.bets, codes: v.codes, balance: v.balance, status: v.status }); return; }
  if (pl.type) ws.push({ t, dir, type: pl.type, body: JSON.parse(red(JSON.stringify(pl.details ?? pl.args ?? null))), serverTime: pl.time });
});
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe' || t.type === 'page')) {
  const s = t.targetId === G.page.targetId ? G.s : (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  await c.send('Network.enable', {}, s).catch(() => {});
}
let LV = L;
const pick = async () => {
  if (!L.frame) return;
  G.off = await G.offset();
  const m = (p) => p && [p[0] + G.off.x, p[1] + G.off.y];
  LV = { ...L, wake: m(L.wake), bets: L.bets.map(([n, x, y]) => [n, ...m([x, y])]) };
};
const tap = async (label, [x, y], o = {}) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch, ...o }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
const tapRole = async (role, label) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); return tap(label || 'role:' + role, p); };

await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__cm36.state()');
const drain = async () => { const d = await G.ev('window.__cm36.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };

// optional: mute only the music bus (Settings > Sound > Music) so effects can be timed without the playlist
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return !!f&&!!s&&f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
if (process.env.MUTE_MUSIC) {
  if (L.wake) { await pick(); await tap('wake', LV.wake || L.wake); await sleep(900); }
  if (await roleXY('menu-button')) {
    for (let k = 0; k < 4 && !(await roleXY('menu-button-settings')); k++) { if (await roleXY('drawer-close-button')) { await tapRole('drawer-close-button'); await sleep(900); } await tapRole('menu-button'); await sleep(1500); }
    await tapRole('menu-button-settings'); await sleep(1500);
  }
  else { await tapRole('settings-button'); await sleep(1200); }
  G.off = await G.offset();
  if (await musicMuted() === false) {
    const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const e=c.querySelector('[data-role=mute-toggle]')||c.querySelector('[data-role=sound-control]');e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await tap('music-mute', [p[0] + G.off.x, p[1] + G.off.y]); await sleep(700);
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
  note('audio-start', { sink: process.env.AUDIO_SINK, wallclock: Date.now() });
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
await pick(); note('layout', { off: G.off });
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const booked = (s) => /^total bet$/i.test(s.totalTitle || '') && money(s.total) > 0;
const lastWs = (type, after) => ws.filter(w => w.type === type && w.t >= after).at(-1);
for (let r = 1; r <= N; r++) {
  const rec = { round: r, device };
  try {
    await waitFor(x => /DEAL|REBET/.test(x.spin || ''), 40000, 'bets-open');
    await pick();
    if (LV.wake) { await tap('wake', LV.wake); await sleep(900); }
    let s = await st();
    if (!booked(s) && r > 1 && /REBET/.test(s.spin || '')) { await tapRole('spin-button', 'rebet'); await sleep(900); s = await st(); }
    if (!booked(s)) { for (const [name, x, y] of LV.bets) { await tap('bet-' + name, [x, y]); await sleep(600); } await sleep(400); s = await st(); }
    rec.book = s.total; rec.balanceBefore = s.balance;
    const tb = epoch() - 6000; rec.chips = ws.filter(w => w.type === 'CLIENT_BET_CHIP' && w.t > tb).map(w => w.codes);
    if (!booked(s)) throw new Error('no book placed');
    await sleep(1000);
    rec.deal = (await tapRole('spin-button', 'deal')).t;
    const sb = await waitFor(x => !!x.win, 60000, 'banner'); rec.bannerSeenBy = epoch(); rec.win = sb.win;
    await waitFor(x => /DEAL|REBET/.test(x.spin || '') && !x.win, 40000, 'bets-open-after');
    rec.betsOpenSeenBy = epoch();
    await sleep(800);
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.count = s2.recent;
    const gr = lastWs('GameResult', rec.deal); rec.result = gr && gr.body;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session has expired/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, win: rec.win, bal: rec.balanceAfter, err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await G.ev('window.__cm36.stop()').catch(() => {});
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, N, layout: L, inputs, rounds, obsLog, frameTimes, ws }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

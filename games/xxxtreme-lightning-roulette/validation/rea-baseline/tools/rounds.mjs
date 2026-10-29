// node rounds.mjs OUTDIR DEVICE SPEED N [--no-video] [--rebet-pill]
// Plays N timed rounds of the public demo at SPEED (normal|fast) on DEVICE (a key of LAYOUT) and records:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - a 60 fps CDP screencast piped into h264 (frame i's epoch time is frames.json[i]).
// It never mutates game state, timers, RNG or responses. Bets: 0.10 on Red and 0.10 straight on 17
// (one outside, one inside), so both win and loss scenes occur; later rounds use REBET.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

// Canvas targets in CSS px of the game page, measured from this campaign's own betting-view stills.
export const LAYOUT = {
  desktop: { chip: [537, 760], bets: [['red', 670, 670], ['17', 707, 441]], spin: [1240, 760], idle: [700, 120], touch: false, sc: { w: 1440, h: 900 } },
  // portrait: game-frame coordinates; two variants because the wrapper's CLOSE GAME bar (45 px) comes and goes
  portrait: { chip: [50, 248], bets: [['red', 123, 338], ['17', 286, 362]], spin: [50, 683], idle: [300, 15], touch: true, sc: { w: 780, h: 1688 }, frame: true },
  'portrait-nobar': { chip: [50, 266], bets: [['red', 123, 358], ['17', 286, 382]], spin: [50, 722], idle: [300, 15], touch: true, sc: { w: 780, h: 1688 }, frame: true },
  landscape: { chip: [341, 262], bets: [['red', 397, 202], ['17', 420, 94]], spin: [679, 262], idle: [600, 10], touch: true, sc: { w: 1688, h: 780 }, frame: true },
  'landscape-nobar': { chip: [329, 297], bets: [['red', 397, 229], ['17', 418, 106]], spin: [711, 297], idle: [600, 10], touch: true, sc: { w: 1688, h: 780 }, frame: true },
  small: { chip: [383, 612], bets: [['red', 476, 547], ['17', 503, 384]], spin: [882, 612], idle: [500, 160], touch: false, sc: { w: 1024, h: 768 } },
  desktopx: { chip: [540, 738], bets: [['red', 670, 646], ['17', 707, 418]], spin: [1240, 740], idle: [700, 120], touch: false, sc: { w: 1440, h: 900 } },
};

const [out, device, speed, nStr, ...flags] = process.argv.slice(2);
const L = LAYOUT[device]; if (!L) throw new Error('unknown device ' + device);
const N = +nStr; const VIDEO = !flags.includes('--no-video');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
let LV = L;
const pick = async () => {
  if (!L.frame) return;
  G.off = await G.offset();
  LV = G.off.y < 20 && LAYOUT[device + '-nobar'] ? LAYOUT[device + '-nobar'] : L;
  const m = (p) => [p[0] + G.off.x, p[1] + G.off.y];
  LV = { ...LV, chip: m(LV.chip), spin: m(LV.spin), bets: LV.bets.map(([n, x, y]) => [n, ...m([x, y])]), variant: G.off.y < 20 ? 'nobar' : 'bar' };
};
const tap = async (label, [x, y], o = {}) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch, ...o }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
const tapRole = async (role) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); await tap('role:' + role, p); };

// game traffic: every JSON response of the game frame is kept privately (net.private.jsonl, gitignored
// evidence); outcomes.json later keeps only the sanitized outcome fields. Nothing is altered.
const netRecs = []; const netPend = new Map();
await c.send('Network.enable', { maxTotalBufferSize: 50e6, maxResourceBufferSize: 5e6 }, G.g).catch(() => {});
c.on(async m => {
  if (m.sessionId !== G.g) return;
  if (m.method === 'Network.responseReceived' && /json|text\/plain/.test(m.params.response.mimeType)) netPend.set(m.params.requestId, m.params.response);
  if (m.method === 'Network.loadingFinished' && netPend.has(m.params.requestId)) {
    const r = netPend.get(m.params.requestId); netPend.delete(m.params.requestId);
    const u = new URL(r.url); const rec = { t: epoch(), url: u.origin + u.pathname, status: r.status };
    try { const b = await c.send('Network.getResponseBody', { requestId: m.params.requestId }, G.g, 15000); rec.body = b.base64Encoded ? null : b.body.slice(0, 200000); } catch (e) { rec.err = e.message.slice(0, 60); }
    netRecs.push(rec);
  }
  if (m.method === 'Network.webSocketFrameReceived' || m.method === 'Network.webSocketFrameSent') {
    const pd = m.params.response && m.params.response.payloadData;
    if (typeof pd === 'string') netRecs.push({ t: epoch(), ws: m.method.endsWith('Sent') ? 'sent' : 'recv', body: pd.slice(0, 200000) });
  }
});
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__cm36.state()');
const drain = async () => { const d = await G.ev('window.__cm36.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(40); } throw new Error('timeout ' + label); };

// wake the betting view (the reference starts an attract tour after ~20 s idle)
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: L.idle[0], y: L.idle[1] }, G.s);
await sleep(2500);
// optional: mute only the music bus (Settings > Music) so effects can be timed without the playlist.
// Works on an open Settings panel: desktop's Settings window or the phone's Menu > Settings drawer.
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return !!f&&!!s&&f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
const muteMusicInOpenSettings = async () => {
  G.off = await G.offset();
  if (await musicMuted() === false) {
    const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const e=c.querySelector('[data-role=mute-toggle]')||c.querySelector('[data-role=speaker]');e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await tap('music-mute', [p[0] + G.off.x, p[1] + G.off.y]); await sleep(700);
  }
  note('music-muted', { muted: await musicMuted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
};
if (process.env.MUTE_MUSIC && await roleXY('settings-button')) {
  await tapRole('settings-button'); await sleep(1100);
  await muteMusicInOpenSettings();
  await tapRole('window-settings_close'); await sleep(800);
}
// speed: desktop has a bottom-right speed menu; phones keep it in Menu > Settings > Game speed (radio)
const hasDropdown = await roleXY('dropdown-button');
if (hasDropdown) {
  await tapRole('dropdown-button'); await sleep(700);
  await tapRole(speed); await sleep(900);
} else {
  for (let k = 0; k < 4 && !(await roleXY('menu-button-settings')); k++) {
    if (await roleXY('drawer-close-button')) { await tapRole('drawer-close-button'); await sleep(900); }
    await tapRole('menu-button'); await sleep(1200);
  }
  await tapRole('menu-button-settings'); await sleep(1600);
  if (process.env.MUTE_MUSIC) await muteMusicInOpenSettings();
  for (let k = 0; k < 4; k++) {
    if (await G.ev(`document.getElementById('game-speed-option-${speed}').checked`)) break;
    G.off = await G.offset();
    // the Game speed card can sit below the drawer's fold on a landscape phone: bring it into view first
    const lp = await G.ev(`(()=>{const l=document.querySelector('label[for=game-speed-option-${speed}]');l.scrollIntoView({block:'center'});const r=l.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await sleep(400);
    await tap('speed-option-' + speed, [lp[0] + G.off.x, lp[1] + G.off.y]); await sleep(900);
  }
  var radio = await G.ev(`[...document.querySelectorAll('input[id^=game-speed-option-]')].filter(e=>e.checked).map(e=>e.value).join(',')`);
  await tapRole('drawer-close-button'); await sleep(1200);
}
const speedIcon = (await G.ev(`[...document.querySelectorAll('[data-role^=speed-icon]')].filter(e=>e.getBoundingClientRect().width>0).map(e=>e.dataset.role).join(',')`)) + '|' + (typeof radio === 'undefined' ? '' : radio);
note('speed-set', { speed, speedIcon });
if (!speedIcon.includes(speed)) console.log('WARN speed not confirmed', speedIcon);
await screenshot(c, G.s, path.join(out, 'start.png'), fs);

// optional audio: the instance's own null-sink monitor, wall-clock stamped
let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
// recorder
let ff = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-threads', '2', '-c:v', 'libx264', '-preset', 'veryfast', '-tune', 'zerolatency', '-bf', '0', '-crf', '24', '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  ff.stdin.on('error', e => console.log('WARN encoder', e.message));
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), w: m.params.metadata.deviceWidth, h: m.params.metadata.deviceHeight, sy: m.params.metadata.scrollOffsetY });
      if (ff.stdin.writable) ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: L.sc.w, maxHeight: L.sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}

await pick(); note('layout', { variant: LV.variant || 'fixed', off: G.off });
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const booked = (s) => /^total bet$/i.test(s.totalTitle || '') && money(s.total) > 0;
await waitFor(x => !x.win, 40000, 'idle-before-start');
for (let r = 1; r <= N; r++) {
  const rec = { round: r, speed, device };
  try {
    await pick();
    let s = await st();
    if (!booked(s)) {
      if (r > 1) { await tap('rebet', LV.spin); await sleep(900); s = await st(); }
      if (!booked(s)) {
        await tap('chip-0.10', LV.chip); await sleep(400);
        for (const [name, x, y] of LV.bets) { await tap('bet-' + name, [x, y]); await sleep(450); }
        await sleep(400); s = await st();
      }
    }
    rec.book = s.total; rec.balanceBefore = s.balance;
    if (!booked(s)) throw new Error('no book placed');
    await sleep(1200);
    rec.spin = (await tap('spin', LV.spin)).t;
    const sb = await waitFor(x => !!x.win, 60000, 'banner');
    rec.bannerSeenBy = epoch(); rec.win = sb.win;
    await waitFor(x => !x.win, 30000, 'banner-gone');
    rec.bannerGoneBy = epoch();
    await sleep(1800);
    const s2 = await st(); rec.balanceAfter = s2.balance; rec.recent = s2.recent;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED/i.test(document.body.innerText)`).catch(() => null); await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {}); }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, recent: rec.recent, win: rec.win && rec.win.slice(0, 40), err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 3)) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, speed, N, layout: L, inputs, rounds, obsLog, frameTimes }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
await fs.writeFile(path.join(out, 'net.private.jsonl'), netRecs.map(x => JSON.stringify(x)).join('\n'));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
c.close(); process.exit(0);

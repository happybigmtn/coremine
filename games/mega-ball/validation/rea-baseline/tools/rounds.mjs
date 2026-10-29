// node rounds.mjs OUTDIR DEVICE SPEED N [BUNDLES] [--no-video]
// Plays N timed rounds of the public First Person Mega Ball demo at SPEED (fast|normal|slow; the reference
// labels slow "Relax") and records:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - the game frame's websocket messages (type and time; full bodies only in ws.private.jsonl, gitignored),
//  - the CDP screencast as h264 on a real-time 60 fps timeline: each frame held until the next one's compositor
//    timestamp (capture-lib.mjs startVideo; NVENC, VIDEO_CODEC=libx264 on a GPU-less node); frames.json[i] is
//    source frame i's times, video.json how they map onto the video,
//  - optional audio from the instance's private null sink (AUDIO_SINK), wall-clock stamped.
// Book: BUNDLES is a comma list of card bundles cycled per round (default 10,1,25,10); each round buys
// one bundle at the default $0.20 card and presses PLAY. It never mutates game state, timers, RNG or responses.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot, evaluate } from './cdp.mjs';
import { applyProfile, coverageExit, speedConfirmation, startVideo, videoMeta, viewportMismatch } from './capture-lib.mjs';
// Exit codes: 0 every requested round completed; 2 incomplete coverage (evidence kept); 3 the phone Settings
// drawer did not open (campaign.sh retries); 4 the viewport is not the device profile's; 5 the requested
// speed was not confirmed (no round is played).

const SC = { desktop: { w: 1440, h: 900 }, small: { w: 1024, h: 768 }, portrait: { w: 780, h: 1688 }, landscape: { w: 1688, h: 780 } };
const [out, device, speed, nStr, bundlesArg, ...flags] = process.argv.slice(2);
const N = +nStr; const VIDEO = !flags.includes('--no-video') && bundlesArg !== '--no-video';
const BUNDLES = (bundlesArg && !bundlesArg.startsWith('--') ? bundlesArg : '10,1,25,10').split(',');
const touch = device === 'portrait' || device === 'landscape';
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = []; const wsLog = [];
// every device: apply its profile in this session (overrides end with the session that set them, so
// launch.mjs's are gone), then measure the page and refuse to record a viewport that is not the profile's
// (METRICS=WxHxD replaces the profile's size)
await applyProfile((m, p, sid) => c.send(m, p, sid), [G.s, G.g], device, process.env.METRICS);
await sleep(touch ? 3500 : 1500); G.off = await G.offset();
const viewport = JSON.parse(await evaluate(c, G.s, 'JSON.stringify({w:innerWidth,h:innerHeight,dpr:devicePixelRatio})'));
const failRun = async (code, failure, extra = {}) => {
  console.log('FAILED', failure);
  await screenshot(c, G.s, path.join(out, `failed-${code}.png`), fs).catch(() => {});
  await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, speed, N, bundles: BUNDLES, viewport, failure, inputs, rounds: [], obsLog: [], frameTimes: [], wsLog: [], ...extra }, null, 0));
  c.close(); process.exit(code);
};
{ const bad = viewportMismatch(device, viewport, process.env.METRICS); if (bad) await failRun(4, bad); }
const wsPrivate = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
c.on(m => {
  if ((m.method !== 'Network.webSocketFrameReceived' && m.method !== 'Network.webSocketFrameSent') || m.sessionId !== G.g) return;
  const p = m.params.response.payloadData; let type = null;
  try { const j = JSON.parse(p); type = j.payload?.type || j.type || (j.log ? 'log' : null); } catch {}
  if (type === 'metrics.ping' || type === 'metrics.pong') return;
  const e = { t: epoch(), dir: m.method.endsWith('Sent') ? 'sent' : 'recv', type, len: p.length };
  wsLog.push(e);
  if (/^(GameResult|State|RepeatInfo|GenerateCards|StartGame|RepeatAndStartGame|RepeatLastGameGeneration|balanceUpdated|log)$/.test(type || '')) wsPrivate.push({ ...e, body: p });
});
await c.send('Network.enable', {}, G.g);
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2,r.width,r.height]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y, p[2], p[3]]);
const tap = async (label, [x, y], o = {}) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch, ...o }); return e; };
const tapRole = async (role, label) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); return tap(label || 'role:' + role, p); };

await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__mbobs.state()');
const drain = async () => { const d = await G.ev('window.__mbobs.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(30); } throw new Error('timeout ' + label); };
const visible = (s, role) => { const v = s['op:' + role]; return !!v && parseFloat(v) > 0.5; };

// close the How To Play drawer if it is open; then the speed (desktop: bottom-right dropdown)
if (await roleXY('drawer-close-button')) { await tapRole('drawer-close-button'); await sleep(900); }
for (const r of ['popup-bubble-close-button', 'toast-close']) if (await roleXY(r)) { await tapRole(r); await sleep(700); }
// optional: mute only the Music bus (Settings > Music) so effects can be timed without the music bed
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');return !!f&&!!s&&f.getBoundingClientRect().width<0.1*s.getBoundingClientRect().width})()`);
if (process.env.MUTE_MUSIC && await roleXY('settings-button')) {
  await tapRole('settings-button'); await sleep(1100);
  if (await musicMuted() === false) {
    G.off = await G.offset();
    const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const e=c.querySelector('[data-role=mute-toggle]');const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    await tap('music-mute', [p[0] + G.off.x, p[1] + G.off.y]); await sleep(700);
  }
  note('music-muted', { muted: await musicMuted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs);
  await tapRole('window-settings_close'); await sleep(800);
}
const iconRoles = async () => JSON.parse(await G.ev(`JSON.stringify([...document.querySelectorAll('[data-role^=speed-icon-]')].filter(e=>e.getBoundingClientRect().width>0).map(e=>e.dataset.role))`));
let radios = null;
if (await roleXY('dropdown-button')) {
  // desktop: the bottom-right dropdown, retried until the speed icon shows the requested rate
  for (let attempt = 0; attempt < 3; attempt++) {
    await tapRole('dropdown-button'); await sleep(800);
    await tapRole(speed, 'speed-' + speed); await sleep(1000);
    if (speedConfirmation(speed, await iconRoles(), null).confirmed) break;
  }
} else if (await roleXY('menu-button')) {
  // phones: Menu > Settings > Game speed (radio inputs game-speed-option-*), then close the drawer
  const hasRadio = () => G.ev(`!!document.getElementById('game-speed-option-${speed}')`);
  for (let attempt = 0; attempt < 4 && !(await hasRadio()); attempt++) {
    if (await roleXY('drawer-close-button')) { await tapRole('drawer-close-button'); await sleep(1000); }
    for (const r of ['popup-bubble-close-button', 'toast-close']) if (await roleXY(r)) { await tapRole(r); await sleep(700); }
    await tapRole('menu-button'); await sleep(1600);
    if (await roleXY('menu-button-settings')) { await tapRole('menu-button-settings'); await sleep(1800); }
  }
  await screenshot(c, G.s, path.join(out, 'settings-speed.png'), fs);
  if (!(await hasRadio())) { console.log('SPEED-SETTINGS-NOT-OPENED'); c.close(); process.exit(3); }
  for (let k = 0; k < 4; k++) {
    if (await G.ev(`!!document.getElementById('game-speed-option-${speed}')?.checked`)) break;
    G.off = await G.offset();
    const lp = await G.ev(`(()=>{const l=document.querySelector('label[for=game-speed-option-${speed}]');if(!l)return null;l.scrollIntoView({block:'center'});const r=l.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    if (!lp) { await sleep(1000); continue; }
    await sleep(400); await tap('speed-option-' + speed, [lp[0] + G.off.x, lp[1] + G.off.y]); await sleep(900);
  }
  radios = JSON.parse(await G.ev(`JSON.stringify([...document.querySelectorAll('input[id^=game-speed-option-]')].filter(e=>e.checked).map(e=>e.id.replace('game-speed-option-','')))`));
  await tapRole('drawer-close-button'); await sleep(1200);
}
// the requested rate must be read back before any round is played: an unconfirmed selection would
// publish another rate's timings under this one (session.json speedConfirmed; analyse/aggregate skip it)
const speedCheck = speedConfirmation(speed, await iconRoles(), radios);
note('speed-set', { speed, speedSeen: speedCheck.seen, speedConfirmed: speedCheck.confirmed });
if (!speedCheck.confirmed) await failRun(5, `speed ${speed} not confirmed: seen ${JSON.stringify(speedCheck.seen)}`, { speedConfirmed: false, speedSeen: speedCheck.seen });
await screenshot(c, G.s, path.join(out, 'start.png'), fs);

let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
let video = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  video = startVideo(path.join(out, 'screencast.mkv'));
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      const ts = m.params.metadata.timestamp * 1000;
      scTimes.push({ ts, rx: epoch() });
      video.frame(Buffer.from(m.params.data, 'base64'), ts); frameCount++;
    }
  });
  const sc = SC[device] || SC.desktop;
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 75, maxWidth: sc.w, maxHeight: sc.h, everyNthFrame: 1 }, G.s);
  await sleep(500);
}
const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
for (let r = 1; r <= N; r++) {
  const bundle = BUNDLES[(r - 1) % BUNDLES.length];
  const rec = { round: r, speed, device, bundle: +bundle };
  try {
    await waitFor(s => visible(s, 'bet-panel') && !s.gameResult, 60000, 'bets-open');
    rec.betsOpenSeen = epoch();
    await sleep(700);
    let s = await st(); rec.balanceBefore = s.balance;
    rec.buy = (await tapRole('buy-card-button-' + bundle, 'buy-' + bundle)).t;
    s = await waitFor(x => /total bet/i.test(x.totalTitle || '') && money(x.total) > 0, 8000, 'booked');
    rec.book = s.total; rec.bookedSeen = epoch();
    await sleep(900);
    rec.play = (await tapRole('rng-play-button', 'play')).t;
    await waitFor(x => !visible(x, 'bet-panel'), 10000, 'panel-gone');
    await waitFor(x => !!x.gameResult || visible(x, 'game-result'), 90000, 'result');
    rec.resultSeen = epoch(); s = await st(); rec.gameResult = s.gameResult; rec.powerBall = s.powerBall;
    await waitFor(x => visible(x, 'bet-panel'), 60000, 'bets-reopen');
    rec.betsReopenSeen = epoch();
    s = await st(); rec.balanceAfter = s.balance; rec.lastWin = s.totalTitle + ' ' + s.total;
    await sleep(600);
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|session.*expired|disconnected/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, bundle, book: rec.book, result: rec.gameResult && rec.gameResult.slice(0, 40), mega: rec.powerBall, err: rec.error }));
  if (rec.expired || (rec.error && rounds.filter(x => x.error).length > 2)) break;
}
let videoSummary = null;
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(500); videoSummary = await video.close(); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs);
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, speed, speedConfirmed: true, speedSeen: speedCheck.seen, viewport, N, bundles: BUNDLES, inputs, rounds, obsLog, frameTimes, wsLog }, null, 0));
await fs.writeFile(path.join(out, 'ws.private.jsonl'), wsPrivate.map(x => JSON.stringify(x)).join('\n'));
if (VIDEO) {
  await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
  await fs.writeFile(path.join(out, 'video.json'), JSON.stringify(videoMeta(videoSummary, scTimes)));
}
const exit = coverageExit(rounds, N);
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount, exit ? `INCOMPLETE ${rounds.filter(x => !x.error).length}/${N}` : 'complete');
c.close(); process.exit(exit);

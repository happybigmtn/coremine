// node rounds.mjs OUTDIR DEVICE N [--no-video] [--policy=mixed|stand|basic] [--seed=S] [--chip=IDX]
// games-local LBJ research driver, adapted from CM-36's rounds.mjs. Plays N timed rounds of the public
// First Person Lightning Blackjack demo on DEVICE and records:
//  - every input with its epoch time and geometry (attributable companion driver),
//  - the read-only DOM observer log (observer.js) and every rAF frame time,
//  - the game frame's WebSocket frames (time, direction, size, message type; payloads kept only in the
//    private ws.private.jsonl, never committed),
//  - a CDP screencast piped into h264 (frame i's epoch time is frames.json[i]).
// It never mutates game state, timers, RNG or responses. Book: one chip on the Main spot (the 100% Lightning
// fee is added by the game); later rounds use REBET. Decisions follow a seeded policy so that Hit, Stand,
// Double, Split and the insurance prompt are all exercised.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';

// Canvas targets in CSS px of the game page (desktop: the /mobile-game/ tab, game frame at y=45),
// measured from this campaign's own betting-view stills (explore/01-placed.png).
export const LAYOUT = {
  desktop: { chips: [[530, 700], [604, 707], [681, 707], [758, 707], [835, 700]], spot: [720, 637], idle: [720, 450], touch: false, sc: { w: 1440, h: 900 } },
  small: { chips: null, spot: null, idle: [512, 300], touch: false, sc: { w: 1024, h: 768 } },
  // portrait (390x844 DPR 3, /mobile-game/ tab, game frame at y=45): from layout/portrait-390x844-betting.png;
  // the chip rail is a swipeable carousel (the $5 chip sits at its centre-left on a fresh launch)
  portrait: { metrics: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true }, chips: [[131, 530]], spot: [195, 399], dismiss: [343, 87], idle: [195, 300], touch: true, sc: { w: 780, h: 1688 }, frame: true },
  landscape: { chips: null, spot: null, idle: [420, 150], touch: true, sc: { w: 1688, h: 780 }, frame: true },
};

const [out, device, nStr, ...flags] = process.argv.slice(2);
const L = LAYOUT[device]; if (!L) throw new Error('unknown device ' + device);
const opt = (k, d) => { const f = flags.find(x => x.startsWith(`--${k}=`)); return f ? f.split('=')[1] : d; };
const N = +nStr; const VIDEO = !flags.includes('--no-video');
const POLICY = opt('policy', 'mixed'); let seed = +opt('seed', 7); const CHIP = +opt('chip', 0);
const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
if (process.env.LAYOUT_JSON) Object.assign(L, JSON.parse(process.env.LAYOUT_JSON));
await fs.mkdir(out, { recursive: true });
process.on('unhandledRejection', e => console.log('ignored-rejection', String(e).slice(0, 120)));
const c = await connect(); const G = await attachGame(c);
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = []; const ws = [];
const note = (label, extra = {}) => { const e = { t: epoch(), label, ...extra }; inputs.push(e); return e; };
const tap = async (label, [x, y], o = {}) => { const e = note(label, { x, y }); await mouse(c, G.s, x, y, { touch: L.touch, ...o }); return e; };
const roleXY = (role, text) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.top<innerHeight${text ? `&&/${text}/i.test(e.innerText)` : ''}});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const tapRole = async (role, text) => { G.off = await G.offset(); const p = await roleXY(role, text); if (!p) throw new Error('no role ' + role); return tap('role:' + role, p); };

// A sanitized summary of the game messages: cards, offers, statuses, payouts and the Lightning block only
// (no ids, tokens, balances of other wallets or transaction references).
const cards = (h) => (h.cards || []).map(x => x.card).join(' ');
const hands = (seats) => (seats || []).flatMap(s => (s.hands || []).map(h => ({ cards: cards(h), offer: h.decisionOffer, made: h.decisionsMade, status: h.status })));
const dealer = (d) => d ? { first: d.first && d.first.card, hidden: d.hidden && d.hidden.card ? d.hidden.card : (d.hidden ? '?' : ''), rest: (d.rest || []).map(x => x.card), ins: d.insuranceProposed, bj: d.dealerHasBlackjack } : null;
function summarise(type, pl) {
  const d = pl.details || {};
  if (type === 'Game' && d.payload) return { active: hands(d.payload.active ? [d.payload.active] : []).filter(h => h.status === 'DecisionPending').map(h => h.cards), hands: hands(d.payload.seat), dealer: dealer(d.payload.dealerCards), bets: (d.seatBets || []).flatMap(s => s.bets.map(b => [b.betSpot, b.amount])), evenMoney: d.payload.offerEvenMoney, lightning: d.lightning };
  if (type === 'DecisionMaking' && d.decisionMaking) { const m = d.decisionMaking; return { active: hands(m.active ? [m.active] : []).filter(h => h.status === 'DecisionPending').map(h => h.cards), hands: hands(m.seatCards || m.seat || (m.payload && m.payload.seat)), dealer: dealer(m.dealerCards), keys: Object.keys(m).slice(0, 12) }; }
  if (type === 'Resolved' && d.resolvedPayload) return { hands: hands(d.resolvedPayload.seatCards), dealer: dealer(d.resolvedPayload.dealerCards), payouts: (d.seatBets || []).flatMap(s => s.bets.map(b => [b.betSpot, b.amount, b.payout && b.payout.multiplier, b.payout && b.payout.winAmount])), insuranceWon: d.resolvedPayload.insuranceWon, lightning: d.lightning };
  if (pl.log && pl.log.value && pl.log.value.message && /CLIENT_(RECEIVED|PRESSED)_BJ/.test(type)) return { msg: pl.log.value.message };
  return null;
}
let lastActive = null; // the server's active hand awaiting a decision (cards), from Game / DecisionMaking
const RANK = (c) => { const r = c.slice(0, -1); return r === 'A' ? 1 : /^[KQJT]$|^10$/.test(r) ? 10 : +r; };
const scoreOf = (cs) => { if (!cs) return null; const v = cs.split(' ').filter(Boolean).map(RANK); const h = v.reduce((a, b) => a + b, 0); return v.includes(1) && h + 10 <= 21 ? `${h}/${h + 10}` : `${h}`; };
// WebSocket frames of the game (both page and game-frame sessions)
const wsFile = await fs.open(path.join(out, 'ws.private.jsonl'), 'w');
c.on(m => {
  if (m.method !== 'Network.webSocketFrameReceived' && m.method !== 'Network.webSocketFrameSent') return;
  const p = m.params.response && m.params.response.payloadData; if (typeof p !== 'string') return;
  const dir = m.method.endsWith('Sent') ? 'out' : 'in'; const t = epoch();
  let type = null; let sum = null;
  try {
    const j = JSON.parse(p); const pl = j.payload || j;
    type = pl.type || (pl.log && pl.log.type) || null;
    sum = summarise(type, pl);
  } catch {}
  ws.push({ t, dir, type, n: p.length, ...(sum ? { sum } : {}) });
  if (sum && sum.active) lastActive = sum.active[0] || null;
  wsFile.write(JSON.stringify({ t, dir, type, p }) + '\n');
});
for (const sid of new Set([G.s, G.g])) await c.send('Network.enable', {}, sid).catch(() => {});

// phones: (re)apply the page's device metrics and touch emulation; a popup tab otherwise falls back to the
// headless default window once the launcher's session has gone
if (L.metrics) {
  await c.send('Emulation.setDeviceMetricsOverride', L.metrics, G.s);
  await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, G.s).catch(() => {});
  await sleep(2500); G.off = await G.offset();
}
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__lbj.state()');
const drain = async () => { const d = await G.ev('window.__lbj.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const waitFor = async (pred, ms, label) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(30); } throw new Error('timeout ' + label); };

await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: L.idle[0], y: L.idle[1] }, G.s).catch(() => {});
await sleep(1500);
if (L.dismiss) { await tap('dismiss-demo-banner', L.dismiss); await sleep(900); }
// optional: mute only the Music bus (Settings > Music) so effect onsets can be timed without the playlist
const musicMuted = () => G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');if(!c)return null;const f=c.querySelector('[data-role=fill]'),s=c.querySelector('[data-role=slider]');const m=c.querySelector('[data-role=mute-toggle]');return {fill:f?f.getBoundingClientRect().width:null,slider:s?s.getBoundingClientRect().width:null,cls:m?String(m.className.baseVal??m.className):null,html:m?m.innerHTML.length:null}})()`);
if (process.env.MUTE_MUSIC) {
  await tapRole('settings-button'); await sleep(1100);
  note('music-before', { state: await musicMuted() });
  G.off = await G.offset();
  const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control]');const e=c.querySelector('[data-role=mute-toggle]');const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
  await tap('music-mute', [p[0] + G.off.x, p[1] + G.off.y]); await sleep(700);
  note('music-after', { state: await musicMuted() });
  await screenshot(c, G.s, path.join(out, 'settings-music.png'), fs).catch(() => {});
  await tapRole('window-settings_close'); await sleep(800);
}
await screenshot(c, G.s, path.join(out, 'start.png'), fs).catch(() => {});

let fa = null;
if (process.env.AUDIO_SINK) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  note('audio-start', { sink: process.env.AUDIO_SINK });
}
let ff = null; let frameCount = 0; const scTimes = [];
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', ...(process.env.VIDEO_CODEC === 'h264_nvenc' ? ['-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '24'] : ['-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '28', '-threads', '2']), '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), w: m.params.metadata.deviceWidth, h: m.params.metadata.deviceHeight });
      ff.stdin.write(Buffer.from(m.params.data, 'base64')); frameCount++;
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: Math.round(L.sc.w * (+process.env.SC_SCALE || 1)), maxHeight: Math.round(L.sc.h * (+process.env.SC_SCALE || 1)), everyNthFrame: 1 }, G.s);
  await sleep(500);
}

const money = (s) => s ? +s.replace(/[^0-9.]/g, '') : NaN;
const decisionsOf = (s) => (s.decisions || '').split(',').filter(Boolean).filter(d => !d.includes('(x)')).map(d => d.split('@')[0]).filter((d, i, a) => a.indexOf(d) === i);
const enabledDec = (s) => decisionsOf(s).filter(d => +((s.decisions.split(',').find(x => x.startsWith(d)) || '@0').split('@')[1]) >= 0.9);
const statusHas = (s, re) => (s.status || '').split(' | ').some(x => re.test(x.split('@')[0]) && +x.split('@')[1] >= 0.9);
// the player's hand marker is the lowest one on screen
const playerTotal = (s) => {
  const h = (s.hands || '').split(' | ').filter(Boolean).map(x => { const [t, rest] = x.split('@'); const [top] = rest.split(','); return { t, top: +top }; });
  if (!h.length) return null; h.sort((a, b) => b.top - a.top); return h[0].t;
};
const choose = (s) => {
  const d = enabledDec(s); const tot = scoreOf(lastActive) || playerTotal(s) || ''; const nums = tot.split('/').map(Number).filter(x => !isNaN(x)); const hi = nums.length ? Math.max(...nums.filter(x => x <= 21), nums[0]) : 0; const lo = nums.length ? Math.min(...nums) : 0;
  if (d.some(x => /insurance|^no$|^yes$/.test(x))) { const no = d.find(x => /no-insurance|^no$/.test(x)); const yes = d.find(x => /^insurance$|^yes$/.test(x)); return (rnd() < 0.3 && yes) ? yes : (no || d[0]); }
  if (POLICY === 'stand') return d.includes('stand') ? 'stand' : d[0];
  if (d.includes('split') && rnd() < 0.7) return 'split';
  if (d.includes('double') && ((lo >= 9 && lo <= 11) || (POLICY === 'mixed' && rnd() < 0.08))) return 'double';
  if (d.includes('hit') && (hi <= 11 || (hi <= 16 && rnd() < 0.6) || (POLICY === 'mixed' && hi === 17 && nums.length > 1 && rnd() < 0.5))) return 'hit';
  return d.includes('stand') ? 'stand' : d[0];
};

await waitFor(x => /REBET|DEAL/.test(x.deal || ''), 40000, 'betting-before-start').catch(() => {});
for (let r = 1; r <= N; r++) {
  const rec = { round: r, device, policy: POLICY, decisions: [] };
  try {
    let s = await st();
    rec.balanceBefore = s.balance;
    if (!(money(s.total) > 0)) {
      if (/REBET/.test(s.deal || '')) { rec.rebet = (await tapRole('spin-button')).t; await sleep(700); s = await st(); }
      if (!(money(s.total) > 0)) {
        await tap('chip', L.chips[CHIP]); await sleep(450); rec.place = (await tap('spot', L.spot)).t; await sleep(700); s = await st();
      }
    }
    rec.book = s.total;
    if (!(money(s.total) > 0)) throw new Error('no book placed');
    await waitFor(x => /DEAL/.test(x.deal || '') && !/REBET/.test(x.deal || ''), 5000, 'deal-label').catch(() => {});
    await sleep(500 + Math.round(rnd() * 400));
    rec.deal = (await tapRole('spin-button')).t;
    // a press that lands while the button is still settling is ignored by the reference: retry, logged
    for (let k = 0; k < 3; k++) {
      const ok = await waitFor(x => !/DEAL|REBET/.test(x.deal || ''), 2500, 'deal-accepted').then(() => true, () => false);
      if (ok) break;
      rec.dealRetries = (rec.dealRetries || 0) + 1;
      if (k < 2) await tapRole('spin-button').catch(() => {});
    }
    // decisions until the round leaves the player's turn: poll for an enabled decision set or the round end
    for (let k = 0; k < 12; k++) {
      const s2 = await waitFor(x => enabledDec(x).length > 0 || /REBET|DEAL/.test(x.deal || ''), 60000, 'decision-or-end');
      if (enabledDec(s2).length === 0) break;
      await sleep(250 + Math.round(rnd() * 500)); // a human-like reaction time; logged with the input
      const s3 = await st(); if (enabledDec(s3).length === 0) continue;
      const d = choose(s3);
      const e = await tapRole(d).catch(err => ({ t: epoch(), err: err.message }));
      rec.decisions.push({ t: e.t, d, total: scoreOf(lastActive) || playerTotal(s3), cards: lastActive, offered: enabledDec(s3) });
      await waitFor(x => enabledDec(x).length === 0 || x.decisions !== s3.decisions, 8000, 'decision-taken').catch(() => {});
    }
    rec.endSeen = epoch();
    await waitFor(x => /REBET|DEAL/.test(x.deal || '') && statusHas(x, /PLACE YOUR BETS/i), 30000, 'betting-open').catch(() => {});
    rec.bettingSeen = epoch();
    await sleep(1200 + Math.round(rnd() * 800));
    const s4 = await st(); rec.balanceAfter = s4.balance;
  } catch (e) {
    rec.error = e.message;
    rec.expired = await G.ev(`/SESSION EXPIRED|SESSION HAS EXPIRED|INACTIV/i.test(document.body.innerText)`).catch(() => null);
    await screenshot(c, G.s, path.join(out, `error-r${r}.png`), fs).catch(() => {});
  }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, dec: rec.decisions.map(x => `${x.total}:${x.d}`).join(' '), bal: rec.balanceAfter, err: rec.error }));
  if (rec.expired || rounds.filter(x => x.error).length > 3) break;
}
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s).catch(() => {}); await sleep(500); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => { fa.kill('SIGINT'); }, 3000); }); }
await screenshot(c, G.s, path.join(out, 'end.png'), fs).catch(() => {});
await drain();
await wsFile.close();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ device, N, policy: POLICY, layout: L, inputs, rounds, obsLog, frameTimes, ws }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done rounds', rounds.length, 'errors', rounds.filter(x => x.error).length, 'frames', frameCount);
await G.ev('window.__lbj && window.__lbj.stop()').catch(() => {});
c.close(); process.exit(0);

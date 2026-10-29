// node session.mjs OUTDIR PROFILE N [--net] [--audio] [--sides] [--seats=K] [--insure] [--noscreencast]
// One process: public launch (as CM-36's launch.mjs) + N timed rounds with the read-only observer, input log,
// WebSocket event log (message type + public card/decision fields only), screencast and optional audio.
// Public product page -> consent -> age gate -> "Launch game"; the demo opens in a new tab.
// PROFILE: one of lib.mjs's PROFILES with a click map in layout.json: desktop (1440x900, live
//          map), wide (1440x810) and wide_small (1024x576; derived maps, unverified until a live
//          run confirms them). small, portrait and landscape are marked unsupported and exit 2
//          before any browser target is created (BJ-19 C1). The window/screen must already match.
// --audio records the monitor of $BJ_REA_SINK (default bj_rea_sink), the sink start-chrome.sh
//          points Chromium at. Exit status: 0 when every round completed, 1 when any failed.
// --net records every response (url without query, status, type, size, sha256) and keeps
// script/json/css/svg bodies in OUTDIR/bodies (private; never committed).
import fs from 'node:fs/promises'; import path from 'node:path'; import crypto from 'node:crypto';
import { connect, sleep, mouse, evaluate, epoch, screenshot, attachGame } from './cdp.mjs';
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { PROFILES, layoutFor, audioSource, bettingAgain, exitStatus } from './lib.mjs';
const IOS_UA = process.env.MOBILE_UA || 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36';
const ENTRY = process.env.ENTRY || 'https://games.evolution.com/first-person/first-person-blackjack/';

const [out, profName = 'desktop', nStr = '1', ...flags] = process.argv.slice(2);
const N = +nStr;
// Validate the profile and its click map before launching or navigating anything (BJ-19 C1).
const resolved = layoutFor(profName, JSON.parse(readFileSync(new URL('./layout.json', import.meta.url), 'utf8')));
if (!resolved.ok) { console.error(`session.mjs: ${resolved.error}`); process.exit(2); }
const LAYOUT = resolved.map;
const P = PROFILES[profName]; const NET = flags.includes('--net');
await fs.mkdir(path.join(out, 'bodies'), { recursive: true });
const c = await connect();
const log = []; const L = (k, v) => { const e = { t: epoch(), k, v }; log.push(e); console.log(k, JSON.stringify(v ?? '').slice(0, 200)); };

const prep = async (s) => {
  if (P.mobile) await c.send('Emulation.setUserAgentOverride', { userAgent: IOS_UA, platform: 'Linux armv8l' }, s);
  await c.send('Emulation.setDeviceMetricsOverride', { width: P.w, height: P.h, deviceScaleFactor: P.dpr, mobile: P.mobile }, s);
  if (P.mobile) await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, s);
  await c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] }, s);
  await c.send('Page.enable', {}, s);
};

const responses = [];
const netSessions = new Set();
const enableNet = async (s) => {
  if (netSessions.has(s)) return; netSessions.add(s);
  await c.send('Network.enable', { maxTotalBufferSize: 200e6, maxResourceBufferSize: 50e6 }, s).catch(() => {});
};
const pendingBodies = new Map();
const wsLog = []; const SNIFF = flags.includes('--sniff');
const pick = (o, depth = 0) => { // keep only public game fields; drop ids, tokens, urls
  if (o === null || typeof o !== 'object') return o;
  if (Array.isArray(o)) return o.slice(0, 40).map(x => pick(x, depth + 1));
  const r = {};
  for (const [k, v] of Object.entries(o)) {
    if (/token|sig|session|url|user|player(Id|Name)|screenName|casino|ip|uuid|transaction|^id$|Id$/i.test(k) && !/seatId|handId/i.test(k)) continue;
    if (depth > 12) continue;
    r[k] = pick(v, depth + 1);
  }
  return r;
};
c.on(m => {
  if (m.method !== 'Network.webSocketFrameReceived' && m.method !== 'Network.webSocketFrameSent') return;
  const p = m.params.response && m.params.response.payloadData; if (typeof p !== 'string') return;
  const e = { t: epoch(), ts: m.params.timestamp, dir: m.method.endsWith('Sent') ? 'out' : 'in', len: p.length };
  try { const j = JSON.parse(p); const inner = j.args ?? j.data ?? j.payload ?? null; e.type = j.type || (inner && inner.type) || j.event || null; e.msg = pick(j); } catch { e.raw = p.slice(0, 40); }
  wsLog.push(e);
});
c.on(async m => {
  if (!NET) return;
  if (m.method === 'Network.responseReceived') pendingBodies.set(m.params.requestId, { s: m.sessionId, r: m.params.response, type: m.params.type });
  if (m.method === 'Network.loadingFinished' && pendingBodies.has(m.params.requestId)) {
    const { s, r, type } = pendingBodies.get(m.params.requestId); pendingBodies.delete(m.params.requestId);
    const u = new URL(r.url); const clean = u.origin + u.pathname;
    const rec = { t: epoch(), url: clean, status: r.status, mime: r.mimeType, type, encoded: m.params.encodedDataLength };
    try {
      const b = await c.send('Network.getResponseBody', { requestId: m.params.requestId }, s, 30000);
      const buf = Buffer.from(b.body, b.base64Encoded ? 'base64' : 'utf8');
      rec.size = buf.length; rec.sha256 = crypto.createHash('sha256').update(buf).digest('hex');
      if (/javascript|json|css|svg|text\/plain/.test(r.mimeType) || /\.(js|json|css|svg)$/.test(u.pathname)) {
        const name = rec.sha256.slice(0, 12) + '-' + path.basename(u.pathname).slice(0, 80);
        await fs.writeFile(path.join(out, 'bodies', name), buf); rec.body = name;
      }
    } catch (e) { rec.bodyError = e.message.slice(0, 80); }
    responses.push(rec);
  }
});
// websocket config flags (only matched key:value pairs are kept; frames themselves are not stored)
const wsFlags = [];
c.on(m => {
  if (!NET || (m.method !== 'Network.webSocketFrameReceived' && m.method !== 'Network.webSocketFrameSent')) return;
  const p = m.params.response && m.params.response.payloadData;
  if (typeof p !== 'string') return;
  for (const x of p.matchAll(/"((?:show|enable|disable)_[a-z_]+|[a-z_]*(?:immersive|quick_spin|game_speed|speed_mode|spin_type)[a-z_]*)"\s*:\s*("[^"]{0,40}"|true|false|-?[0-9.]+)/gi)) wsFlags.push({ t: epoch(), dir: m.method.endsWith('Sent') ? 'sent' : 'received', key: x[1], value: x[2] });
});
// auto-attach to OOPIF children of any attached session so we see game-frame traffic
c.on(m => {
  if (m.method === 'Target.attachedToTarget') {
    const sid = m.params.sessionId;
    (async () => {
      // OOPIF children do not inherit the page's UA/touch emulation: apply it before they run
      if (P.mobile && m.params.targetInfo.type === 'iframe') {
        await c.send('Emulation.setUserAgentOverride', { userAgent: IOS_UA, platform: 'Linux armv8l' }, sid).catch(() => {});
        await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, sid).catch(() => {});
      }
      await c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] }, sid).catch(() => {});
      await enableNet(sid);
      await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, sid).catch(() => {});
      await c.send('Runtime.runIfWaitingForDebugger', {}, sid).catch(() => {});
    })();
  }
});

const { targetInfos } = await c.send('Target.getTargets');
const newPages = [];
c.on(m => { if (m.method === 'Target.targetCreated' && m.params.targetInfo.type === 'page') newPages.push(m.params.targetInfo); });
await c.send('Target.setDiscoverTargets', { discover: true });
const { targetId } = await c.send('Target.createTarget', { url: 'about:blank' });
for (const t of targetInfos) if (t.type === 'page') await c.send('Target.closeTarget', { targetId: t.targetId }).catch(() => {});
const s = (await c.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
await prep(s); await enableNet(s);
await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, s);
L('navigate', ENTRY);
await c.send('Page.navigate', { url: ENTRY }, s);
await sleep(3000);
const find = async (re) => evaluate(c, s, `(()=>{const b=[...document.querySelectorAll('button,a')].find(e=>${re}.test(e.textContent.trim())&&e.offsetParent);if(!b)return null;b.scrollIntoView({block:'center'});const r=b.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2, b.textContent.trim().slice(0,40)];})()`);
for (let i = 0; i < 40 && !(await find('/YES,? I AM (18|21)|I am (18|21)/i')); i++) await sleep(750);
for (const re of ['/^Accept( all)?$/i', '/YES,? I AM (18|21)|I am (18|21)/i']) {
  const p = await find(re); L('gate', { re, found: p && p[2] });
  if (p) { await sleep(300); const q = await find(re); await mouse(c, s, q[0], q[1], { touch: P.mobile }); await sleep(1200); }
}
newPages.length = 0;
let tLaunch = null; let gp = null;
const hasFrame = async () => evaluate(c, s, `!![...document.querySelectorAll('iframe')].find(f=>/evo-games|showcase/.test(f.src))`);
for (let k = 0; k < 4 && !gp && !(await hasFrame()); k++) {
  const p = await find('/Launch game|Play demo|Play now/i'); L('launch-button', p && p[2]);
  if (!p) { await screenshot(c, s, path.join(out, 'no-launch.png'), fs); break; }
  await sleep(300); tLaunch = epoch(); await mouse(c, s, p[0], p[1], { touch: P.mobile }); L('launch-click', { k, t: tLaunch });
  for (let i = 0; i < 60 && !gp; i++) { await sleep(50); gp = newPages.find(t => t.targetId !== targetId); }
}
let gs = s;
if (gp) {
  gs = (await c.send('Target.attachToTarget', { targetId: gp.targetId, flatten: true })).sessionId;
  await prep(gs); await enableNet(gs);
  await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, gs);
  await c.send('Page.bringToFront', {}, gs).catch(() => {});
  L('game-tab', { dt: epoch() - tLaunch });
  await c.send('Target.closeTarget', { targetId }).catch(() => {});
}
// The demo now loads inline (an 862x485 iframe in the product page). Open the iframe's own
// entry URL top-level so the game owns the whole viewport, as a casino lobby launch does.
if (!gp) {
  await sleep(1500);
  const src = await evaluate(c, s, `(()=>{const f=[...document.querySelectorAll('iframe')].find(f=>/evo-games|showcase/.test(f.src));return f?f.src:null})()`);
  L('inline-iframe', src ? new URL(src).origin + new URL(src).pathname : null);
  if (src) { await fs.writeFile(path.join(out, 'entry-url.private.txt'), src); await c.send('Page.navigate', { url: src }, s); L('navigate-entry', 'top-level'); }
}
// wait until the game's canvas exists in some frame and the betting HUD is up
for (let i = 0; i < 60; i++) {
  await sleep(1000);
  const { targetInfos: ts } = await c.send('Target.getTargets');
  if (ts.some(t => t.type === 'iframe' && /evo-games|showcase/.test(t.url)) && i > 12) break;
}

// ---------- the round player ----------
const G = await attachGame(c);
const L2 = (k, v) => L(k, v);
for (let i = 0; i < 120; i++) { const ok = await G.ev(`(()=>{const e=document.querySelector('[data-role=spin-button]');return !!e&&e.getBoundingClientRect().width>0})()`).catch(() => false); if (ok) break; await sleep(1000); }
await sleep(1500);
await screenshot(c, gs, path.join(out, `ready-${profName}.png`), fs);
L('ready', await evaluate(c, gs, `JSON.stringify({w:innerWidth,h:innerHeight,dpr:devicePixelRatio,path:location.pathname})`));
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const inputs = []; const rounds = []; const obsLog = []; const frameTimes = [];
const st = () => G.ev('window.__bj.state()');
const drain = async () => { const d = await G.ev('window.__bj.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
const TOUCH = P.mobile;
const at = async (p) => { G.off = await G.offset(); return [p[0] + G.off.x, p[1] + G.off.y]; };
const tapXY = async (label, p) => { const q = await at(p); const e = { t: epoch(), label, x: q[0], y: q[1] }; inputs.push(e); await mouse(c, G.s, q[0], q[1], { touch: TOUCH }); return e; };
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.top<innerHeight});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
const tapRole = async (role, label) => { const p = await roleXY(role); if (!p) return null; return tapXY(label || 'role:' + role, p); };
const SEATS = +((flags.find(f => f.startsWith('--seats=')) || '--seats=1').split('=')[1]);
const SIDES = flags.includes('--sides'); const INSURE = flags.includes('--insure');
// recorders
let fa = null; let ff = null; const scTimes = [];
if (flags.includes('--audio')) {
  fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', audioSource(), '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  inputs.push({ t: epoch(), label: 'audio-start' });
}
if (!flags.includes('--noscreencast')) {
  // JPEG frames straight to disk (no encoder: NVENC sessions are shared with other agents on this GPU)
  await fs.mkdir(path.join(out, 'frames'), { recursive: true });
  let fi = 0;
  ff = { pending: [] };
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === gs) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, gs).catch(() => {});
      const name = String(fi++).padStart(6, '0') + '.jpg';
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch(), f: name });
      ff.pending.push(fs.writeFile(path.join(out, 'frames', name), Buffer.from(m.params.data, 'base64')));
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 60, maxWidth: LAYOUT.sc[0] / 2, maxHeight: LAYOUT.sc[1] / 2, everyNthFrame: 1 }, gs);
  await sleep(500);
}
const num = (s) => { if (!s) return null; const m = s.split('/').map(x => parseInt(x, 10)); return { hard: m[0], soft: m.length > 1 ? m[1] : null, txt: s }; };
const scores = (s) => (s.scores || '').split(' ').filter(Boolean).map(x => { const [v, xy] = x.split('@'); const [px, py] = xy.split(',').map(Number); return { v, x: px, y: py }; });
const lastOffer = () => { // public decision offer of the active hand from the newest Game / DecisionMaking message
  for (let i = wsLog.length - 1; i >= 0; i--) {
    const e = wsLog[i]; if (e.dir !== 'in' || !e.msg) continue;
    const d = e.msg.payload && e.msg.payload.details; if (!d) continue;
    const a = (d.payload && d.payload.active) || (d.decisionMaking && d.decisionMaking.active);
    if (e.type === 'Resolved') return null;
    if (a && a.hands) { const h = a.hands.find(h => h.status === 'DecisionPending') || a.hands[0]; return { offer: h.decisionOffer || [], cards: (h.cards || []).map(c => c.card), seat: a.seatId, hand: h.handId }; }
  }
  return null;
};
const decide = (s, r) => {
  const sc = scores(s); if (!sc.length) return 'stand';
  const dealer = sc.reduce((a, b) => a.y < b.y ? a : b); const players = sc.filter(x => x !== dealer);
  const me = players.sort((a, b) => b.y - a.y)[0] || dealer;
  const p = num(me.v); const d = parseInt(dealer.v, 10) || 10; const btn = s.buttons || '';
  const tot = p.soft && p.soft <= 21 ? p.soft : p.hard; const soft = !!(p.soft && p.soft <= 21);
  const lo = lastOffer(); const offer = lo ? lo.offer : ['Hit', 'Stand'];
  const ranks = lo ? lo.cards.map(c => c && c[0]) : [];
  if (offer.includes('Split') && ranks.length === 2 && ranks[0] === ranks[1] && (['A', '8'].includes(ranks[0]) || r % 3 === 0)) return 'split';
  if (offer.includes('Double') && !soft && (tot === 10 || tot === 11 || (tot === 9 && r % 4 === 0)) && d < 10) return 'double';
  if (soft) return tot <= 17 ? 'hit' : 'stand';
  if (tot <= 11) return 'hit';
  if (tot >= 17) return 'stand';
  return d >= 7 || d === 1 ? 'hit' : (tot === 12 && d < 4 ? 'hit' : 'stand');
};
const waitFor = async (pred, ms) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const s = await st(); if (pred(s)) return s; await sleep(30); } return null; };
const betting = (s) => /PLACE YOUR BETS/.test(s.status || '') && /DEAL|REBET/.test(s.buttons || '');
const decisionUp = (s) => /\bHIT\b|\bSTAND\b/.test(s.buttons || '') && /DECISION|INSURANCE|EVEN/i.test(s.status || '') ;
const insuranceUp = (s) => /INSURANCE|EVEN MONEY/i.test(s.status || '') && /\bYES\b|\bNO\b|ACCEPT|DECLINE/i.test(s.buttons || '');
if (flags.includes('--mute-music')) {
  await tapRole('settings-button', 'settings'); await sleep(1200);
  await tapRole('tab-settings.sound', 'settings-sound'); await sleep(1000);
  const p = await G.ev(`(()=>{const c=document.querySelector('[data-role=music-sound-control] [data-role=mute-toggle]');if(!c)return null;const r=c.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
  if (p) { await tapXY('music-mute', p); await sleep(700); }
  const fill = await G.ev(`(()=>{const f=document.querySelector('[data-role=music-sound-control] [data-role=fill]');return f?f.getBoundingClientRect().width:null})()`);
  inputs.push({ t: epoch(), label: 'music-state', fill });
  await screenshot(c, gs, path.join(out, 'settings-music.png'), fs);
  await tapRole('window-settings_close', 'settings-close'); await sleep(800);
}
await waitFor(betting, 60000);
for (let r = 1; r <= N; r++) {
  const rec = { round: r, decisions: [] };
  try {
    let s = await waitFor(betting, 60000); if (!s) throw new Error('betting not open');
    rec.balanceBefore = s.balance;
    if (r > 1 && /REBET/.test(s.buttons) && !flags.includes('--norebet')) {
      rec.rebet = (await tapRole('spin-button', 'rebet')).t; await sleep(900); s = await st();
    } else {
      await tapXY('chip', LAYOUT.chip); await sleep(350);
      const order = [2, 1, 3, 0, 4].slice(0, SEATS);
      for (const k of order) { await tapXY('seat-' + k, LAYOUT.seats[k]); await sleep(400); }
      if (SIDES) { await tapXY('pp', LAYOUT.pp); await sleep(400); await tapXY('21+3', LAYOUT.t213); await sleep(400); }
      await sleep(300); s = await st();
    }
    rec.book = s.total;
    if (!/[1-9]/.test(s.total || '')) throw new Error('no book');
    await sleep(800);
    const dl = await tapRole('spin-button', 'deal'); if (!dl) throw new Error('no deal button');
    rec.deal = dl.t;
    if (!(await waitFor(x => !betting(x), 5000))) throw new Error('deal not taken');
    for (let k = 0; k < 14; k++) {
      s = await waitFor(x => insuranceUp(x) || decisionUp(x) || betting(x) || !!x.win, 45000);
      if (!s) throw new Error('stuck');
      if (betting(s) || (s.win && !decisionUp(s))) break;
      await sleep(600 + Math.round(Math.random() * 400));
      s = await st();
      if (insuranceUp(s)) {
        const want = INSURE && r % 2 === 1;
        const b = await G.ev(`(()=>{const L=[...document.querySelectorAll('button,[data-role]')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&/^(${want ? 'YES|ACCEPT|INSURE' : 'NO|DECLINE'})$/i.test((e.innerText||'').trim())});const e=L[L.length-1];if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2,e.dataset.role||e.tagName]})()`);
        if (!b) { const e = await tapRole(want ? 'yes' : 'no', want ? 'insurance-yes' : 'insurance-no'); rec.decisions.push({ t: e && e.t, a: want ? 'insure' : 'no-insurance', status: s.status }); }
        else { const e = await tapXY(want ? 'insurance-yes' : 'insurance-no', [b[0], b[1]]); rec.decisions.push({ t: e.t, a: want ? 'insure' : 'no-insurance', role: b[2], status: s.status }); }
        await sleep(1200); continue;
      }
      if (decisionUp(s)) {
        const a = decide(s, r);
        const e = await tapRole(a, a);
        rec.decisions.push({ t: e && e.t, a, scores: s.scores, buttons: s.buttons });
        // wait for the prompt to drop
        const dropped = await waitFor(x => !decisionUp(x), 4000);
        if (!dropped) { rec.decisions[rec.decisions.length - 1].refused = true; const f = await tapRole(a === 'stand' ? 'hit' : 'stand', 'fallback'); rec.decisions.push({ t: f && f.t, a: a === 'stand' ? 'hit' : 'stand', fallback: true }); await waitFor(x => !decisionUp(x), 4000); }
        continue;
      }
    }
    const end = await bettingAgain(waitFor, betting, 60000); rec.bettingAgain = epoch();
    rec.balanceAfter = end && end.balance; rec.lastWin = end && end.total;
  } catch (e) { rec.error = e.message; rec.expired = await G.ev(`/SESSION EXPIRED|session has expired/i.test(document.body.innerText)`).catch(() => null); await screenshot(c, gs, path.join(out, `error-r${r}.png`), fs).catch(() => {}); }
  rounds.push(rec); await drain();
  console.log(JSON.stringify({ r, book: rec.book, d: rec.decisions.map(x => x.a).join(','), bal: rec.balanceAfter, err: rec.error }));
  if (r % 3 === 0) await screenshot(c, gs, path.join(out, `betting-r${r}.png`), fs).catch(() => {});
  if (rec.expired || rounds.filter(x => x.error).length > 2) break;
}
if (ff) { await c.send('Page.stopScreencast', {}, gs).catch(() => {}); await sleep(400); await Promise.all(ff.pending); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
await drain().catch(() => {});
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ profile: profName, P, flags, N, layout: LAYOUT, log, inputs, rounds, obsLog, frameTimes }));
await fs.writeFile(path.join(out, 'ws.json'), JSON.stringify(wsLog));
if (ff) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
if (NET) await fs.writeFile(path.join(out, `launch-${profName}.json`), JSON.stringify({ profile: profName, P, log, responses }, null, 1));
console.log('done', rounds.length, 'errors', rounds.filter(x => x.error).length, 'ws', wsLog.length);
c.close(); process.exit(exitStatus(rounds));

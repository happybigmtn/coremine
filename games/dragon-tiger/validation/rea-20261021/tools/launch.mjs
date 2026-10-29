// node launch.mjs OUTDIR PROFILE [--net]
// Public product page -> consent -> age gate -> "Launch game"; the demo opens in a new tab.
// PROFILE: desktop (1440x900 dpr1), small (1024x768 dpr1), portrait (390x844 dpr3 touch),
//          landscape (844x390 dpr3 touch). The window/screen must already match (Xvfb + kiosk).
// --net records every response (url without query, status, type, size, sha256) and keeps
// script/json/css/svg bodies in OUTDIR/bodies (private; never committed).
import fs from 'node:fs/promises'; import path from 'node:path'; import crypto from 'node:crypto';
import { connect, sleep, mouse, evaluate, epoch, screenshot } from './cdp.mjs';

export const PROFILES = {
  desktop: { w: 1440, h: 900, dpr: 1, mobile: false },
  small: { w: 1024, h: 768, dpr: 1, mobile: false },
  portrait: { w: 390, h: 844, dpr: 3, mobile: true },
  landscape: { w: 844, h: 390, dpr: 3, mobile: true },
};
const IOS_UA = process.env.MOBILE_UA || 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36';
const ENTRY = 'https://games.evolution.com/first-person/first-person-dragon-tiger/';

const [out, profName = 'desktop', ...flags] = process.argv.slice(2);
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
  if (!NET || netSessions.has(s)) return; netSessions.add(s);
  await c.send('Network.enable', { maxTotalBufferSize: 200e6, maxResourceBufferSize: 50e6 }, s).catch(() => {});
};
const pendingBodies = new Map();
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
await sleep(7000);
const find = async (re) => evaluate(c, s, `(()=>{const b=[...document.querySelectorAll('button,a')].find(e=>${re}.test(e.textContent.trim())&&e.offsetParent);if(!b)return null;b.scrollIntoView({block:'center'});const r=b.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2, b.textContent.trim().slice(0,40)];})()`);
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
// Dragon Tiger: the game's own frame is a nested OOPIF created late; keep this session (and the
// network recorder) alive until a canvas exists in some frame, resuming any target still paused by
// waitForDebuggerOnStart, then wait for the HUD. Exiting earlier leaves the nested frame paused.
const resumeAll = async () => { const { targetInfos: ts } = await c.send('Target.getTargets'); for (const t of ts.filter(t => t.type === 'iframe')) { try { const x = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId; await c.send('Runtime.runIfWaitingForDebugger', {}, x); } catch {} } };
let canvasAt = null;
for (let i = 0; i < 150 && !canvasAt; i++) {
  await sleep(1000); await resumeAll();
  const { targetInfos: ts } = await c.send('Target.getTargets');
  for (const t of ts.filter(t => t.type === 'iframe')) {
    try { const x = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId; const ctxs = []; const off = c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === x) ctxs.push(m.params.context.id); }); await c.send('Runtime.enable', {}, x); await sleep(300); off();
      for (const id of ctxs) { const r = await c.send('Runtime.evaluate', { expression: "document.querySelectorAll('canvas').length", contextId: id, returnByValue: true }, x).catch(() => null); if (r?.result?.value > 0) canvasAt = epoch(); }
      await c.send('Runtime.disable', {}, x); } catch {}
  }
}
L('canvas', { dt: canvasAt && tLaunch ? canvasAt - tLaunch : null });
await sleep(12000); await resumeAll();
await screenshot(c, gs, path.join(out, `ready-${profName}.png`), fs);
const meta = await evaluate(c, gs, `JSON.stringify({w:innerWidth,h:innerHeight,dpr:devicePixelRatio,path:location.pathname})`);
L('ready', meta);
await fs.writeFile(path.join(out, `launch-${profName}.json`), JSON.stringify({ profile: profName, P, log, responses, wsFlags }, null, 1));
console.log('responses', responses.length);
// Emulation overrides live only as long as this CDP session: with THEN set, run the round driver as a
// child while this session (and its phone emulation) stays attached, so the game never sees the
// viewport fall back to the headless window (which makes it reload).
if (process.env.THEN) {
  const { spawn } = await import('node:child_process');
  L('then-start', null);
  const code = await new Promise(r => spawn('bash', ['-c', process.env.THEN], { stdio: 'inherit' }).on('close', r));
  L('then-end', { code });
}
c.close(); process.exit(0);

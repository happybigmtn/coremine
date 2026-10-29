// Dragon Tiger REA research driver (adapted from CM-36): a minimal flat-session CDP client (Node global WebSocket).
// Read-only with respect to the target: it sends input events and reads DOM/screens;
// it never mutates game state, timers, RNG or responses.
export const epoch = () => performance.timeOrigin + performance.now();
export const sleep = ms => new Promise(r => setTimeout(r, ms));

export async function connect(port = +(process.env.CDP_PORT || 9587)) {
  const v = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  const ws = new WebSocket(v.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0; const pend = new Map(); const listeners = new Set();
  ws.onmessage = ev => {
    const m = JSON.parse(ev.data);
    if (m.id && pend.has(m.id)) {
      const p = pend.get(m.id); pend.delete(m.id);
      m.error ? p.j(new Error(`${m.error.message} ${m.error.data || ''}`)) : p.r(m.result);
    } else for (const l of listeners) l(m);
  };
  const send = (method, params = {}, sessionId, ms = 20000) => new Promise((r, j) => {
    const i = ++id; pend.set(i, { r, j });
    ws.send(JSON.stringify({ id: i, method, params, sessionId }));
    setTimeout(() => { if (pend.has(i)) { pend.delete(i); j(new Error(`timeout ${method}`)); } }, ms);
  });
  return { version: v, send, on: f => { listeners.add(f); return () => listeners.delete(f); }, close: () => ws.close() };
}

export async function evaluate(c, sid, expression, { contextId, ms = 10000 } = {}) {
  const r = await c.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true, ...(contextId ? { contextId } : {}) }, sid, ms);
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 500));
  return r.result.value;
}

// Attach to the game tab and to the cross-origin game frame; find the execution context that owns the canvas.
export async function attachGame(c) {
  const { targetInfos } = await c.send('Target.getTargets');
  const page = targetInfos.find(t => t.type === 'page' && /mobile-game|showcase|evo-games/.test(t.url))
    || targetInfos.find(t => t.type === 'page' && /evolution/.test(t.url));
  if (!page) throw new Error('no game page');
  const s = (await c.send('Target.attachToTarget', { targetId: page.targetId, flatten: true })).sessionId;
  // Dragon Tiger: several showcase iframes can exist (wrapper and nested app); take the one whose
  // default execution context holds the game canvas.
  const frames = targetInfos.filter(t => t.type === 'iframe' && /evo-games|showcase/.test(t.url));
  let g = s; let ctx = null;
  for (const frame of frames) {
    let fg;
    try { fg = (await c.send('Target.attachToTarget', { targetId: frame.targetId, flatten: true })).sessionId; } catch { continue; }
    const ctxs = [];
    const offCtx = c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === fg && m.params.context.auxData?.type === 'default') ctxs.push(m.params.context); });
    await c.send('Runtime.enable', {}, fg).catch(() => {}); await sleep(500); offCtx();
    for (const x of ctxs) {
      const r = await c.send('Runtime.evaluate', { expression: "document.querySelectorAll('canvas').length", contextId: x.id, returnByValue: true }, fg).catch(() => null);
      if (r?.result?.value > 0) { ctx = x.id; g = fg; }
    }
    await c.send('Runtime.disable', {}, fg).catch(() => {});
    if (ctx) break;
  }
  // offset of the game's document in page CSS px: OOPIF rect in the page + nested frame rect in the OOPIF
  const nested = `(()=>{if(document.querySelector('canvas'))return {x:0,y:0};const f=[...document.querySelectorAll('iframe')].find(f=>{try{return f.contentDocument&&f.contentDocument.querySelector('canvas')}catch{return false}});if(!f)return {x:0,y:0};const r=f.getBoundingClientRect();return {x:r.x+f.clientLeft,y:r.y+f.clientTop}})()`;
  const offset = async () => {
    if (g === s) return evaluate(c, s, nested);
    const fr = await evaluate(c, s, `(()=>{const f=[...document.querySelectorAll('iframe')].find(f=>/evo-games|showcase/.test(f.src));if(!f)return {x:0,y:0};const r=f.getBoundingClientRect();return {x:r.x+f.clientLeft,y:r.y+f.clientTop}})()`);
    const inner = await evaluate(c, g, nested);
    return { x: fr.x + inner.x, y: fr.y + inner.y };
  };
  const off = await offset();
  return { page, s, g, ctx, off, offset, ev: (expr, ms) => evaluate(c, g, expr, { contextId: ctx, ms }), evPage: (expr, ms) => evaluate(c, s, expr, { ms }) };
}

export async function mouse(c, s, x, y, { hold = 0, touch = false } = {}) {
  if (touch) {
    await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] }, s);
    if (hold) await sleep(hold); else await sleep(60);
    await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }, s);
    return;
  }
  const base = { x, y, button: 'left', clickCount: 1 };
  await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, s);
  await c.send('Input.dispatchMouseEvent', { ...base, type: 'mousePressed' }, s);
  if (hold) await sleep(hold); else await sleep(40);
  await c.send('Input.dispatchMouseEvent', { ...base, type: 'mouseReleased' }, s);
}

export async function drag(c, s, path, { stepMs = 16, touch = false } = {}) {
  const [x0, y0] = path[0];
  if (touch) {
    await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: x0, y: y0 }] }, s);
    for (const [x, y] of path.slice(1)) { await sleep(stepMs); await c.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y }] }, s); }
    await sleep(stepMs); await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }, s);
    return;
  }
  await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x0, y: y0 }, s);
  await c.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: x0, y: y0, button: 'left', buttons: 1, clickCount: 1 }, s);
  for (const [x, y] of path.slice(1)) { await sleep(stepMs); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'left', buttons: 1 }, s); }
  const [xn, yn] = path[path.length - 1];
  await sleep(stepMs); await c.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: xn, y: yn, button: 'left', buttons: 0, clickCount: 1 }, s);
}

export async function screenshot(c, s, file, fs) {
  const { data } = await c.send('Page.captureScreenshot', { format: 'png' }, s, 20000);
  await fs.writeFile(file, Buffer.from(data, 'base64'));
}

// Device emulation is per CDP session: a driver session that does not repeat the launch's phone
// emulation sees the headless window (taps land elsewhere, screenshots re-layout the game).
export const EMU = {
  portrait: { w: 390, h: 844, dpr: 3, mobile: true },
  landscape: { w: 844, h: 390, dpr: 3, mobile: true },
  small: { w: 1024, h: 768, dpr: 1, mobile: false },
  desktop: { w: 1440, h: 900, dpr: 1, mobile: false },
};
const MOBILE_UA = 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36';
export async function emulate(c, sessions, name) {
  const P = EMU[name]; if (!P) return;
  for (const s of sessions) {
    if (P.mobile) await c.send('Emulation.setUserAgentOverride', { userAgent: MOBILE_UA, platform: 'Linux armv8l' }, s).catch(() => {});
    await c.send('Emulation.setDeviceMetricsOverride', { width: P.w, height: P.h, deviceScaleFactor: P.dpr, mobile: P.mobile }, s).catch(() => {});
    if (P.mobile) await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, s).catch(() => {});
  }
}

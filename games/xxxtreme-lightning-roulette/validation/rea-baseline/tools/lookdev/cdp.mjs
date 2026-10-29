// Minimal flat-session CDP client for the CM-40 still-picture campaign.
// Research driver only: input, screenshots, read-only DOM geometry. No RNG,
// timer, response or state is replaced; no V8 debugger is used.
export const EP = process.env.XLR_CDP || 'http://127.0.0.1:9483';
export const sleep = ms => new Promise(r => setTimeout(r, ms));
export async function connect() {
  const v = await (await fetch(EP + '/json/version')).json();
  const ws = new WebSocket(v.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0; const pend = new Map(); const listeners = [];
  ws.onmessage = ev => {
    const m = JSON.parse(ev.data);
    if (m.id && pend.has(m.id)) { const p = pend.get(m.id); pend.delete(m.id); m.error ? p.j(new Error(m.error.message + ' ' + (m.error.data || ''))) : p.r(m.result); }
    else for (const l of listeners) l(m);
  };
  const send = (method, params = {}, sessionId) => new Promise((r, j) => { const i = ++id; pend.set(i, { r, j }); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
  return { version: v, send, on: f => listeners.push(f), close: () => ws.close() };
}
export async function evalIn(c, sid, expr, timeout = 15000) {
  const p = c.send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true }, sid);
  const r = await Promise.race([p, new Promise((_, j) => setTimeout(() => j(new Error('eval timeout')), timeout))]);
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 400));
  return r.result.value;
}
export async function click(c, sid, x, y, hold = 0) {
  const base = { x, y, button: 'left', clickCount: 1 };
  await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, sid);
  await c.send('Input.dispatchMouseEvent', { ...base, type: 'mousePressed' }, sid);
  if (hold) await sleep(hold);
  await c.send('Input.dispatchMouseEvent', { ...base, type: 'mouseReleased' }, sid);
}
export async function tap(c, sid, x, y) {
  await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] }, sid);
  await sleep(60);
  await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }, sid);
}

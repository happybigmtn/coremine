// node shot.mjs URL W H OUT.png  -- screenshot one page in the running headless Chromium (CDP)
import fs from 'node:fs/promises';
const [url, W, H, out] = process.argv.slice(2);
const v = await (await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9547}/json/version`)).json();
const ws = new WebSocket(v.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let id = 0; const pend = new Map(); ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id && pend.has(m.id)) { pend.get(m.id)(m); pend.delete(m.id); } };
const send = (method, params = {}, sessionId) => new Promise(r => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
const { result: { sessionId: s } } = await send('Target.attachToTarget', { targetId, flatten: true });
await send('Emulation.setDeviceMetricsOverride', { width: +W, height: +H, deviceScaleFactor: 1, mobile: false }, s);
await send('Page.enable', {}, s); await send('Page.navigate', { url }, s); await new Promise(r => setTimeout(r, 1200));
const r = await send('Page.captureScreenshot', { format: 'png' }, s);
await fs.writeFile(out, Buffer.from(r.result.data, 'base64'));
await send('Target.closeTarget', { targetId }); ws.close(); process.exit(0);

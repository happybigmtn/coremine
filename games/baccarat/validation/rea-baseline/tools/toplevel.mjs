// node toplevel.mjs OUTDIR [WAIT_S] -- open the game frame's own entry URL top-level (as a casino lobby launch does).
// The URL carries a demo token and is written only to OUTDIR/entry-url.private.txt. While the game loads it passively
// records responses (url without query, status, size, sha256; bodies of config/setup JSON kept privately) and
// websocket frames (kept privately), then screenshots the ready state.
import fs from 'node:fs/promises'; import path from 'node:path'; import crypto from 'node:crypto';
import { connect, evaluate, sleep, epoch, screenshot } from './cdp.mjs';
const out = process.argv[2]; const WAIT = +(process.argv[3] || 50);
await fs.mkdir(path.join(out, 'bodies'), { recursive: true });
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const page = targetInfos.find(t => t.type === 'page' && /mobile-game/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: page.targetId, flatten: true })).sessionId;
const src = await evaluate(c, s, `(()=>{const f=[...document.querySelectorAll('iframe')].find(f=>/evo-games|showcase/.test(f.src));return f?f.src:null})()`);
await fs.writeFile(path.join(out, 'entry-url.private.txt'), src);
const responses = []; const ws = []; const pend = new Map();
c.on(async m => {
  if (m.sessionId !== s) return;
  if (m.method === 'Network.responseReceived') pend.set(m.params.requestId, m.params);
  if (m.method === 'Network.loadingFinished' && pend.has(m.params.requestId)) {
    const p = pend.get(m.params.requestId); pend.delete(m.params.requestId);
    const u = new URL(p.response.url); const rec = { t: epoch(), url: u.origin + u.pathname, status: p.response.status, mime: p.response.mimeType, type: p.type };
    try {
      const b = await c.send('Network.getResponseBody', { requestId: m.params.requestId }, s, 30000);
      const buf = Buffer.from(b.body, b.base64Encoded ? 'base64' : 'utf8'); rec.size = buf.length; rec.sha256 = crypto.createHash('sha256').update(buf).digest('hex');
      if (/showcase\.evo-games\.com\/(config|setup|style)$/.test(rec.url) || /\/(config|setup)$/.test(u.pathname)) { rec.body = path.basename(u.pathname) + '.private.json'; await fs.writeFile(path.join(out, 'bodies', rec.body), buf); }
    } catch (e) { rec.bodyError = e.message.slice(0, 60); }
    responses.push(rec);
  }
  if (m.method === 'Network.webSocketFrameReceived' || m.method === 'Network.webSocketFrameSent') ws.push([epoch(), m.method.endsWith('Sent') ? 'out' : 'in', m.params.response.payloadData]);
});
await c.send('Network.enable', { maxTotalBufferSize: 200e6, maxResourceBufferSize: 50e6 }, s);
await c.send('Page.enable', {}, s);
const tNav = epoch();
await c.send('Page.navigate', { url: src }, s);
console.log('navigated', new URL(src).origin + new URL(src).pathname);
await sleep(WAIT * 1000);
await screenshot(c, s, path.join(out, 'ready-toplevel.png'), fs);
await fs.writeFile(path.join(out, 'toplevel.json'), JSON.stringify({ tNav, responses }, null, 1));
await fs.writeFile(path.join(out, 'ws-load.private.json'), JSON.stringify(ws));
console.log('responses', responses.length, 'ws', ws.length);
c.close(); process.exit(0);

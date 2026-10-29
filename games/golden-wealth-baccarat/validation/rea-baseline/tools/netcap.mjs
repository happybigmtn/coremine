// node netcap.mjs OUTDIR SECONDS -- reload the game tab and record every response (url without query, status,
// mime, size, sha256) from all frames; keep js/json/css/svg/text bodies in OUTDIR/bodies (private, gitignored).
// Session (launch/config) response bodies are dropped: they carry the demo token.
import fs from 'node:fs/promises'; import path from 'node:path'; import crypto from 'node:crypto';
import { connect, sleep, epoch } from './cdp.mjs';
const [out, secs = '40'] = process.argv.slice(2);
await fs.mkdir(path.join(out, 'bodies'), { recursive: true });
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const p = targetInfos.find(t => t.type === 'page' && /mobile-game/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: p.targetId, flatten: true })).sessionId;
const pend = new Map(); const rows = [];
const SESSION = /\/(entry|setup|config|log|start|api|session|token)/;
c.on(async m => {
  if (m.method === 'Target.attachedToTarget') { const sid = m.params.sessionId; await c.send('Network.enable', { maxTotalBufferSize: 300e6, maxResourceBufferSize: 60e6 }, sid).catch(()=>{}); await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sid).catch(()=>{}); }
  if (m.method === 'Network.responseReceived') pend.set(m.params.requestId, { s: m.sessionId, r: m.params.response, type: m.params.type });
  if (m.method === 'Network.loadingFinished' && pend.has(m.params.requestId)) {
    const { s: sid, r, type } = pend.get(m.params.requestId); pend.delete(m.params.requestId);
    if (r.url.startsWith('data:')) return;
    const u = new URL(r.url); const rec = { t: epoch(), url: u.origin + u.pathname, status: r.status, mime: r.mimeType, type, encoded: m.params.encodedDataLength };
    if (SESSION.test(u.pathname) && !/\.(js|css|json|png|jpg|webp|mp3|ogg|m4a|woff2?|ktx2|glb|babylon|env|dds|basis)$/.test(u.pathname)) {
      rec.session = true;
      // the table config: keep only presentation keys (speed, animation, timers, sound, free hands, shuffle);
      // every other key (tokens, ids, player data) is dropped before anything is written
      if (/\/config$/.test(u.pathname)) try {
        const b = await c.send('Network.getResponseBody', { requestId: m.params.requestId }, sid, 30000);
        const flat = {}; const walk = (o, k0) => { if (o && typeof o === 'object') { for (const [k, v] of Object.entries(o)) walk(v, k0 ? k0 + '.' + k : k); } else flat[k0] = o; };
        walk(JSON.parse(b.body), '');
        const keep = Object.fromEntries(Object.entries(flat).filter(([k, v]) => /speed|skip|anim|duration|timer|timeout|delay|sound|voice|music|free_?hand|shuffl|cut_?card|squeeze|autoplay|immersive|camera|fps|quality|multiplier|fee|payout|max_win|limit|chip|bead|road|decor|theme|disable_|enable_|show_/i.test(k) && !/token|session|player_?id|user|nick|email|signature|jwt|auth|ip$/i.test(k) && !(typeof v === 'string' && v.length > 200)));
        await fs.writeFile(path.join(out, 'config-key-names.json'), JSON.stringify(Object.keys(flat).filter(k => !/token|signature|jwt/i.test(k)), null, 0));
        await fs.writeFile(path.join(out, 'config-presentation-keys.json'), JSON.stringify(keep, null, 1)); rec.keptKeys = Object.keys(keep).length;
      } catch (e) { rec.configError = e.message.slice(0, 80); }
      rows.push(rec); return;
    }
    try {
      const b = await c.send('Network.getResponseBody', { requestId: m.params.requestId }, sid, 30000);
      const buf = Buffer.from(b.body, b.base64Encoded ? 'base64' : 'utf8');
      rec.size = buf.length; rec.sha256 = crypto.createHash('sha256').update(buf).digest('hex');
      if (/javascript|json|css|svg|text\/plain|application\/babylon$/.test(r.mimeType) || /\.(js|json|css|svg|babylon)$/.test(u.pathname)) {
        const name = rec.sha256.slice(0, 12) + '-' + path.basename(u.pathname).slice(0, 80);
        await fs.writeFile(path.join(out, 'bodies', name), buf); rec.body = name;
      }
    } catch (e) { rec.bodyError = e.message.slice(0, 80); }
    rows.push(rec);
  }
});
await c.send('Network.enable', { maxTotalBufferSize: 300e6, maxResourceBufferSize: 60e6 }, s);
await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, s);
await c.send('Page.reload', { ignoreCache: true }, s);
await sleep(+secs * 1000);
await fs.writeFile(path.join(out, 'network.json'), JSON.stringify(rows, null, 1));
console.log('responses', rows.length, 'bodies', rows.filter(r => r.body).length);
c.close(); process.exit(0);

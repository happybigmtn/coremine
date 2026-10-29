// node explore.mjs OUTDIR BUNDLE -- one exploratory round: buy BUNDLE cards, PLAY, and every 1.5 s keep a
// screenshot and a read-only dump of visible data-role texts; also logs websocket message types (sanitized).
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, bundle = '10'] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const ws = [];
c.on(m => { if ((m.method === 'Network.webSocketFrameReceived' || m.method === 'Network.webSocketFrameSent') && m.sessionId === G.g) {
  const p = m.params.response.payloadData; let type = null, keys = null;
  try { const j = JSON.parse(p); type = j.type || j.payload?.type || j.args?.type || null; keys = Object.keys(j.payload || j.args || j).slice(0, 12); } catch {}
  ws.push({ t: epoch(), dir: m.method.endsWith('Sent') ? 'sent' : 'recv', type, keys, len: p.length, head: p.slice(0, 300) });
}});
await c.send('Network.enable', {}, G.g);
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
const dump = () => G.ev(`(()=>{const o={};for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0))continue;const cs=getComputedStyle(e);if(cs.visibility==='hidden'||cs.display==='none'||+cs.opacity<0.05)continue;const k=e.dataset.role;if(o[k])continue;o[k]=[Math.round(r.x),Math.round(r.y),Math.round(r.width),Math.round(r.height),(e.innerText||'').replace(/\\s+/g,' ').trim().slice(0,80)]}return o})()`);
const snaps = [];
const snap = async (tag) => { const t = epoch(); const d = await dump(); const f = `${String(snaps.length).padStart(3,'0')}-${tag}.png`; await screenshot(c, G.s, path.join(out, f), fs); snaps.push({ t, tag, f, d }); };
await snap('before');
let p = await roleXY('buy-card-button-' + bundle); const t0 = epoch(); await mouse(c, G.s, p[0], p[1]); snaps.push({ t: t0, tag: 'click-buy', p });
await sleep(1500); await snap('after-buy');
p = await roleXY('rng-play-button'); const t1 = epoch(); await mouse(c, G.s, p[0], p[1]); snaps.push({ t: t1, tag: 'click-play', p });
for (let i = 0; i < 70; i++) { await sleep(1000); await snap('t' + i); }
await fs.writeFile(path.join(out, 'explore.json'), JSON.stringify({ off: G.off, snaps, ws }, null, 1));
console.log('ws types', [...new Set(ws.map(w => w.dir + ':' + w.type))].join(' '));
c.close(); process.exit(0);

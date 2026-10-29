// node act.mjs OUTPREFIX ROLE [ROLE...] -- click each visible data-role element in turn (centre; logged),
// then keep a screenshot and a read-only dump of visible data-roles. ROLE "hover:NAME" moves the mouse only;
// "key:NAME" sends a key press; "wait:MS" waits; "hold:NAME:MS" presses and holds; "shot:TAG" keeps an extra screenshot.
import fs from 'node:fs/promises';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [prefix, ...roles] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
// phones: re-apply the page's device metrics in this session (overrides end with the session that set them)
if (process.env.METRICS) { const [w, h, d] = process.env.METRICS.split('x').map(Number); await c.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: d, mobile: true, screenOrientation: w > h ? { type: 'landscapePrimary', angle: 90 } : { type: 'portraitPrimary', angle: 0 } }, G.s); for (const sid of new Set([G.s, G.g])) await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, sid).catch(() => {}); await new Promise(r => setTimeout(r, 3500)); G.off = await G.offset(); }
const log = [];
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
const touch = !!process.env.TOUCH;
for (const r of roles) {
  if (r.startsWith('wait:')) { await sleep(+r.slice(5)); continue; }
  if (r.startsWith('key:')) { const key = r.slice(4) === 'Space' ? ' ' : r.slice(4); await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code: key===' '?'Space':key.length===1?'Key'+key.toUpperCase():key, windowsVirtualKeyCode: key===' '?32:key.length===1?key.toUpperCase().charCodeAt(0):0 }, G.s); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key }, G.s); log.push({ t: epoch(), key }); await sleep(800); continue; }
  if (r.startsWith('hold:')) { const [, name, ms] = r.split(':'); const p = await roleXY(name); if (!p) { console.log('missing', name); continue; } const t = epoch(); await mouse(c, G.s, p[0], p[1], { touch, hold: +ms }); log.push({ t, role: name, hold: +ms, p }); await sleep(900); continue; }
  if (r.startsWith('shot:')) { await screenshot(c, G.s, prefix + '-' + r.slice(5) + '.png', fs); log.push({ t: epoch(), shot: r.slice(5) }); continue; }
  const hover = r.startsWith('hover:'); const name = hover ? r.slice(6) : r;
  const p = await roleXY(name); if (!p) { console.log('missing', name); log.push({ t: epoch(), missing: name }); continue; }
  if (hover) await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1] }, G.s); else await mouse(c, G.s, p[0], p[1], { touch });
  log.push({ t: epoch(), role: name, hover, p }); await sleep(900);
}
const d = await G.ev(`(()=>{const o=[];for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0))continue;const cs=getComputedStyle(e);if(cs.visibility==='hidden'||cs.display==='none'||+cs.opacity<0.05)continue;o.push([e.dataset.role,Math.round(r.x),Math.round(r.y),Math.round(r.width),Math.round(r.height),cs.fontSize,cs.fontWeight,cs.color,cs.backgroundColor,e.children.length?'':(e.textContent||'').trim().slice(0,60)])}return {w:innerWidth,h:innerHeight,o,text:document.body.innerText.slice(0,3000)}})()`);
await screenshot(c, G.s, prefix + '.png', fs);
await fs.writeFile(prefix + '.json', JSON.stringify({ off: G.off, log, ...d }, null, 1));
console.log([...new Set(d.o.map(x => x[0]))].join(' '));
c.close(); process.exit(0);

// node act.mjs ACTIONS_JSON [OUT.png]  -- ad-hoc attributable inputs on the game page; prints each with epoch time
// actions: {move:[x,y]} {click:[x,y],hold?} {role:"data-role"} {key:"Escape"} {wait:ms} {shot:"file"} {drag:[[x,y],...]}
import fs from 'node:fs/promises';
import { connect, attachGame, mouse, drag, screenshot, sleep, epoch } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const touch = !!process.env.TOUCH;
// phones: re-apply the page's device metrics (a popup tab falls back to the headless default window)
if (process.env.METRICS) { await c.send('Emulation.setDeviceMetricsOverride', JSON.parse(process.env.METRICS), G.s); await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, G.s); await sleep(1500); G.off = await G.offset(); }
const roleXY = async (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
for (const a of JSON.parse(process.argv[2])) {
  const t = epoch();
  if (a.move) await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a.move[0], y: a.move[1] }, G.s);
  else if (a.click) await mouse(c, G.s, a.click[0], a.click[1], { hold: a.hold, touch });
  else if (a.drag) await drag(c, G.s, a.drag, { touch });
  else if (a.role) { const p = await roleXY(a.role); if (!p) { console.log('no role', a.role); continue; } await mouse(c, G.s, p[0], p[1], { touch }); }
  else if (a.key) { await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key: a.key, code: a.code || a.key }, G.s); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: a.key, code: a.code || a.key }, G.s); }
  else if (a.wait) await sleep(a.wait);
  else if (a.shot) await screenshot(c, G.s, a.shot, fs);
  else if (a.roles) console.log(JSON.stringify(await G.ev(`[...document.querySelectorAll('[data-role]')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0}).map(e=>{const r=e.getBoundingClientRect();return [e.dataset.role,(e.innerText||'').slice(0,40).replace(/\\n/g,'|'),[r.x,r.y,r.width,r.height].map(Math.round)]}).filter(x=>${a.roles}.test(x[0]))`)));
  console.log(Math.round(t), JSON.stringify(a));
}
c.close(); process.exit(0);

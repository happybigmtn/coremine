// node explore.mjs OUT SECONDS ACTIONS_JSON -- install the observer, run attributable actions, record the
// observer log for SECONDS and a screencast (screenshots every STEP ms if SHOTS=1). Read-only besides input.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, secs, acts] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const inputs = [];
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
for (const a of JSON.parse(acts)) {
  const t = epoch();
  if (a.role) { const p = await roleXY(a.role); if (!p) { console.log('no role', a.role); continue; } await mouse(c, G.s, p[0], p[1]); }
  else if (a.click) await mouse(c, G.s, a.click[0], a.click[1]);
  else if (a.wait) await sleep(a.wait);
  else if (a.shot) await screenshot(c, G.s, path.join(out, a.shot), fs);
  inputs.push({ t, ...a });
}
const shots = [];
const t0 = epoch();
let k = 0;
while (epoch() - t0 < +secs * 1000) {
  if (process.env.SHOTS) { const t = epoch(); const f = `s${String(k++).padStart(4, '0')}.png`; await screenshot(c, G.s, path.join(out, f), fs); shots.push([t, f]); await sleep(+(process.env.STEP || 500)); }
  else await sleep(250);
}
const d = await G.ev('window.__dc.drain()', 20000);
await fs.writeFile(path.join(out, 'explore.json'), JSON.stringify({ inputs, shots, log: d.log, ft: d.ft.length }, null, 0));
for (const [t, k2, v] of d.log) if (k2 !== 'roles') console.log(Math.round(t - inputs[0].t), k2, String(v).slice(0, 220));
c.close(); process.exit(0);

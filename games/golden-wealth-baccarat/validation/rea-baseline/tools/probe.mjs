// node probe.mjs OUTDIR ACTIONS_JSON SECONDS -- install the read-only observer, run attributable actions, then keep
// sampling for SECONDS while taking a screenshot every SHOT_MS (default 500) ms; writes probe.json and shots.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, acts, secs] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const inputs = [];
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
for (const a of JSON.parse(acts)) {
  if (a.click) { inputs.push({ t: epoch(), ...a }); await mouse(c, G.s, a.click[0], a.click[1], { touch: !!process.env.TOUCH }); }
  else if (a.role) { const p = await roleXY(a.role); inputs.push({ t: epoch(), ...a, p }); if (p) await mouse(c, G.s, p[0], p[1], { touch: !!process.env.TOUCH }); }
  else if (a.wait) await sleep(a.wait);
}
const t0 = epoch(); let k = 0; const shots = [];
while (epoch() - t0 < +secs * 1000) {
  const f = path.join(out, `s${String(k++).padStart(3, '0')}.png`); const t = epoch();
  await screenshot(c, G.s, f, fs); shots.push([t, path.basename(f)]);
  await sleep(Math.max(0, +(process.env.SHOT_MS || 500) - (epoch() - t)));
}
const d = await G.ev('window.__cm36.drain()', 20000);
await G.ev('window.__cm36.stop()');
await fs.writeFile(path.join(out, 'probe.json'), JSON.stringify({ off: G.off, inputs, shots, log: d.log }, null, 0));
console.log('shots', shots.length, 'log', d.log.length);
c.close(); process.exit(0);

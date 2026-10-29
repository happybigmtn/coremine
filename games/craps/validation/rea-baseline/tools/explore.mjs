// node explore.mjs OUTDIR ACTIONS_JSON SECONDS_AFTER -- install the read-only observer, run
// attributable inputs (same grammar as act.mjs), then keep observing for SECONDS_AFTER seconds while
// taking a screenshot every SHOT_MS (env, default 500). Writes OUTDIR/explore.json.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, drag, screenshot, sleep, epoch } from './cdp.mjs';
import { assertPrivateOut } from './private-out.mjs';
const [out, actsJson, secs = '20'] = process.argv.slice(2);
assertPrivateOut(out); // reference stills stay private
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const touch = !!process.env.TOUCH; const SHOT = +(process.env.SHOT_MS || 500);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const inputs = []; const obs = []; const ft = []; const shots = [];
const roleXY = async (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.top<innerHeight});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
for (const a of JSON.parse(actsJson)) {
  const t = epoch();
  if (a.click) await mouse(c, G.s, a.click[0], a.click[1], { hold: a.hold, touch });
  else if (a.move) await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a.move[0], y: a.move[1] }, G.s);
  else if (a.drag) await drag(c, G.s, a.drag, { touch, stepMs: a.stepMs || 16 });
  else if (a.role) { const p = await roleXY(a.role); if (!p) { console.log('no role', a.role); inputs.push({ t, ...a, missing: true }); continue; } await mouse(c, G.s, p[0], p[1], { touch }); a.at = p; }
  else if (a.key) { await c.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk || 0 }, G.s); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk || 0 }, G.s); }
  else if (a.wait) await sleep(a.wait);
  else if (a.shot) { await screenshot(c, G.s, path.join(out, a.shot), fs); }
  inputs.push({ t, ...a });
}
const t0 = epoch(); let k = 0;
while (epoch() - t0 < +secs * 1000) {
  const ts = epoch(); const f = `s${String(k++).padStart(3, '0')}.png`;
  await screenshot(c, G.s, path.join(out, f), fs).catch(() => {}); shots.push([ts, f]);
  const d = await G.ev('window.__crx.drain()', 20000); obs.push(...d.log); ft.push(...d.ft);
  const w = SHOT - (epoch() - ts); if (w > 0) await sleep(w);
}
const d = await G.ev('window.__crx.drain()', 20000); obs.push(...d.log); ft.push(...d.ft);
await G.ev('window.__crx.stop()');
await fs.writeFile(path.join(out, 'explore.json'), JSON.stringify({ off: G.off, inputs, shots, obs, ft }));
const T = inputs.length ? inputs[0].t : t0;
for (const [t, k2, v] of obs) if (k2 !== 'roles') console.log(Math.round(t - T), k2, String(v).slice(0, 110));
c.close(); process.exit(0);

// node stills.mjs OUTDIR PREFIX DEVICE  -- named stills through one round: each is a PNG plus the
// read-only DOM layout record of lookdev/still.mjs (CM-40's tool). Inputs: chip 0.10, Red and 17
// (rounds.mjs LAYOUT), SPIN. The time of each still from the SPIN input is written to stills-times.json:
// the capture child's own screenshot time (still-time.mjs), not the launch time (kept as <name>@requested).
import fs from 'node:fs/promises'; import path from 'node:path';
import { runStill } from './still-time.mjs';
import { connect, attachGame, mouse, sleep, epoch } from './cdp.mjs';
import { LAYOUT } from './rounds-layout.mjs';
const [out, prefix, device] = process.argv.slice(2);
let L = LAYOUT[device]; const c = await connect(); const G = await attachGame(c);
if (L.frame && (await G.offset()).y < 20 && LAYOUT[device + '-nobar']) L = LAYOUT[device + '-nobar'];  // the wrapper bar comes and goes
const port = process.env.CDP_PORT || '9483';
const times = {}; let t0 = null;
const still = async (name) => {
  const r = await runStill(new URL('./lookdev/still.mjs', import.meta.url).pathname, [out, `${prefix}-${name}`], { XLR_CDP: `http://127.0.0.1:${port}`, KEEP_POINTER: '1' }, t0 ?? epoch());
  console.log(name, r.stdout.slice(0, 120), r.error ? r.error.slice(0, 100) : '');
  if (t0 !== null) { times[name] = r.ms; times[`${name}@requested`] = r.requested_ms; }
};
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const st = () => G.ev('window.__cm36.state()');
const off = L.frame ? await G.offset() : { x: 0, y: 0 }; const m = p => [p[0] + off.x, p[1] + off.y];
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: m(L.idle)[0], y: m(L.idle)[1] }, G.s); await sleep(1500);
const s0 = await st();
if (!/^total bet$/i.test(s0.totalTitle || '') || !(+String(s0.total).replace(/[^0-9.]/g, '') > 0)) {
  await mouse(c, G.s, ...m(L.chip), { touch: L.touch }); await sleep(400);
  for (const [, x, y] of L.bets) { await mouse(c, G.s, ...m([x, y]), { touch: L.touch }); await sleep(450); }
}
await sleep(800); await still('betting');
t0 = epoch(); await mouse(c, G.s, ...m(L.spin), { touch: L.touch });
const at = async (ms, name) => { const w = t0 + ms - epoch(); if (w > 0) await sleep(w); await still(name); };
for (const [ms, name] of (process.env.STILL_PLAN ? JSON.parse(process.env.STILL_PLAN) : [[900, 'gather'], [1700, 'strike'], [3000, 'overview'], [6400, 'tombstones'], [10000, 'spin']])) await at(ms, name);
while (!(await st()).win) await sleep(40);
await still('result');
await sleep(1500); await still('result-hold');
while ((await st()).win) await sleep(60);
await sleep(600); await still('bets-open');
await fs.writeFile(path.join(out, `${prefix}-stills-times.json`), JSON.stringify(times, null, 1));
console.log(JSON.stringify(times)); c.close(); process.exit(0);

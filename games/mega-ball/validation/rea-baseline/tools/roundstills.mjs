// node roundstills.mjs OUTDIR SPEED BUNDLE MS,MS,... -- one round for the still picture: set SPEED (desktop dropdown),
// buy BUNDLE, press PLAY, then at each offset (ms after PLAY) keep a screenshot and a read-only dump of every visible
// data-role box with its type and colour (the same fields act.mjs records). Inputs are logged with epoch times.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, speed, bundle, offs] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const log = [];
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const tapRole = async (role) => { G.off = await G.offset(); const p = await roleXY(role); if (!p) throw new Error('no role ' + role); log.push({ t: epoch(), role, p }); await mouse(c, G.s, p[0], p[1]); };
const DUMP = `(()=>{const o=[];for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0))continue;const cs=getComputedStyle(e);if(cs.visibility==='hidden'||cs.display==='none'||+cs.opacity<0.05)continue;o.push([e.dataset.role,Math.round(r.x),Math.round(r.y),Math.round(r.width),Math.round(r.height),cs.fontSize,cs.fontWeight,cs.color,cs.backgroundColor,e.children.length?'':(e.textContent||'').trim().slice(0,60)])}return {w:innerWidth,h:innerHeight,o}})()`;
if (await roleXY('drawer-close-button')) { await tapRole('drawer-close-button'); await sleep(900); }
await tapRole('dropdown-button'); await sleep(800); await tapRole(speed); await sleep(1200);
await tapRole('buy-card-button-' + bundle); await sleep(1500);
await tapRole('rng-play-button'); const t0 = epoch();
for (const ms of offs.split(',').map(Number)) {
  const wait = t0 + ms - epoch(); if (wait > 0) await sleep(wait);
  const t = epoch(); const d = await G.ev(DUMP); const f = `t${String(ms).padStart(5, '0')}`;
  await screenshot(c, G.s, path.join(out, f + '.png'), fs);
  await fs.writeFile(path.join(out, f + '.json'), JSON.stringify({ off: G.off, at_ms: Math.round(t - t0), ...d }));
}
await fs.writeFile(path.join(out, 'inputs.json'), JSON.stringify({ speed, bundle, t_play: t0, log }));
console.log('done', offs.split(',').length, 'stills');
c.close(); process.exit(0);

// node act.mjs OUT.png STEP... -- read-only UI driver: each STEP is role:<data-role> (click its centre),
// xy:<x>,<y> (click page coords), hover:<x>,<y>, wait:<ms>, shot:<file>, key:<key>. Logs every input with epoch time.
import fs from 'node:fs/promises';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
import { emulate } from './cdp.mjs';
const [out, ...steps] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
await emulate(c, [G.s], process.env.EMU || '');
const log = [];
for (const st of steps) {
  const [k, v] = [st.slice(0, st.indexOf(':')), st.slice(st.indexOf(':') + 1)];
  if (k === 'role') {
    G.off = await G.offset();
    const p = await G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${v}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.left<innerWidth&&r.right>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
    if (!p) { console.log('no role', v); continue; }
    log.push({ t: epoch(), k, v, x: p[0] + G.off.x, y: p[1] + G.off.y }); await mouse(c, G.s, p[0] + G.off.x, p[1] + G.off.y, { touch: !!process.env.TOUCH });
  } else if (k === 'xy') { const [x, y] = v.split(',').map(Number); log.push({ t: epoch(), k, v }); await mouse(c, G.s, x, y, { touch: !!process.env.TOUCH }); }
  else if (k === 'hover') { const [x, y] = v.split(',').map(Number); log.push({ t: epoch(), k, v }); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, G.s); }
  else if (k === 'key') { log.push({ t: epoch(), k, v }); for (const type of ['keyDown', 'keyUp']) await c.send('Input.dispatchKeyEvent', { type, key: v, code: v === ' ' ? 'Space' : v.length === 1 ? 'Key' + v.toUpperCase() : v, windowsVirtualKeyCode: v === ' ' ? 32 : v === 'Escape' ? 27 : v === 'Enter' ? 13 : v.toUpperCase().charCodeAt(0) }, G.s); }
  else if (k === 'wait') await sleep(+v);
  else if (k === 'shot') { await screenshot(c, G.s, v, fs); log.push({ t: epoch(), k, v }); }
  else if (k === 'eval') console.log(JSON.stringify(await G.ev(v)));
}
if (out && out !== '-') await screenshot(c, G.s, out, fs);
console.log(JSON.stringify(log)); c.close(); process.exit(0);

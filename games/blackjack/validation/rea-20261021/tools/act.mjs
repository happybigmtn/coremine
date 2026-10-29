// node act.mjs STEP...  STEP = role:NAME[#n] | text:REGEX | click:x,y (game-frame css px) | move:x,y | hold:x,y,ms | key:Name | wait:ms
// Every input is appended with its epoch time to inputs.log.jsonl (attributable companion driver; read-only otherwise).
import fs from 'node:fs/promises';
import { connect, attachGame, mouse, sleep, epoch } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const TOUCH = !!process.env.TOUCH;
const log = async (e) => { await fs.appendFile(process.env.INPUT_LOG || 'inputs.log.jsonl', JSON.stringify({ t: epoch(), ...e }) + '\n'); console.log(JSON.stringify(e)); };
const at = async (p) => { G.off = await G.offset(); return [p[0] + G.off.x, p[1] + G.off.y]; };
const find = (sel) => G.ev(`(()=>{const L=${sel};const e=L.find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.top<innerHeight&&r.bottom>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
for (const step of process.argv.slice(2)) {
  const i = step.indexOf(':'); const k = step.slice(0, i); const v = step.slice(i + 1); const a = v.split(',').map(Number);
  if (k === 'role' || k === 'text') {
    const sel = k === 'role' ? `[...document.querySelectorAll('[data-role="${v}"]')]` : `[...document.querySelectorAll('button,[data-role],div,span')].filter(e=>e.children.length<4&&new RegExp(${JSON.stringify(v)},'i').test((e.innerText||'').trim()))`;
    const p = await find(sel); if (!p) { await log({ step, error: 'not found' }); continue; }
    const q = await at(p); await log({ step, x: q[0], y: q[1] }); await mouse(c, G.s, q[0], q[1], { touch: TOUCH });
  } else if (k === 'click' || k === 'hold') { const q = await at(a); await log({ step, x: q[0], y: q[1] }); await mouse(c, G.s, q[0], q[1], { touch: TOUCH, hold: a[2] || 0 }); }
  else if (k === 'move') { const q = await at(a); await log({ step }); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: q[0], y: q[1] }, G.s); }
  else if (k === 'wait') { await sleep(a[0]); continue; }
  else if (k === 'key') {
    const key = v === 'Space' ? ' ' : v; const code = /^[0-9]$/.test(v) ? 'Digit' + v : v.length === 1 ? 'Key' + v.toUpperCase() : v;
    const kc = { ' ': 32, Space: 32, Enter: 13, Escape: 27, Backspace: 8, Delete: 46 }[key] || (key.length === 1 ? key.toUpperCase().charCodeAt(0) : 0);
    await log({ step });
    await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: kc, text: key.length === 1 ? key : undefined }, G.s);
    await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: kc }, G.s);
  }
  await sleep(250);
}
c.close(); process.exit(0);

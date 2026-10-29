// node help.mjs OUTDIR -- open the reference's Help, visit every chapter, keep a screenshot and the chapter's
// text (private; the text is the reference's own copy and is never committed or shipped). Read-only apart
// from the clicks that open Help and select chapters.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, screenshot, epoch } from './cdp.mjs';
const out = process.argv[2]; await fs.mkdir(out, { recursive: true });
process.on('unhandledRejection', e => console.log('ignored-rejection', String(e).slice(0, 120)));
const c = await connect(); const G = await attachGame(c);
const xy = async (sel) => { G.off = await G.offset(); const p = await G.ev(`(()=>{const e=${sel};if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`); return p && [p[0] + G.off.x, p[1] + G.off.y]; };
const click = async (sel, label) => { const p = await xy(sel); if (!p) { console.log('missing', label); return false; } await mouse(c, G.s, p[0], p[1]); console.log(Math.round(epoch()), 'click', label); return true; };
await click(`document.querySelector('[data-role=help-button]')`, 'help'); await sleep(1500);
await screenshot(c, G.s, path.join(out, 'help-00.png'), fs);
const roles = await G.ev(`[...document.querySelectorAll('[data-role]')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0}).map(e=>e.dataset.role).filter((x,i,a)=>a.indexOf(x)===i)`);
await fs.writeFile(path.join(out, 'help-roles.json'), JSON.stringify(roles));
// chapters: items in the help navigation (buttons/links with text inside the help window)
const items = await G.ev(`(()=>{const w=document.querySelector('[data-role^=window-help],[data-role*=help-window],[data-role=window-help]')||document.body;return [...w.querySelectorAll('[data-role]')].filter(e=>/chapter|menu-item|nav|tab/i.test(e.dataset.role)&&e.innerText&&e.innerText.trim().length<60).map(e=>({role:e.dataset.role,text:e.innerText.trim()}))})()`);
await fs.writeFile(path.join(out, 'help-items.json'), JSON.stringify(items, null, 1));
console.log('items', items.length);
let k = 1;
for (const it of items) {
  const ok = await click(`[...document.querySelectorAll('[data-role="${it.role}"]')].find(e=>e.innerText.trim()===${JSON.stringify(it.text)})`, it.text);
  if (!ok) continue;
  await sleep(900);
  const name = String(k++).padStart(2, '0');
  await screenshot(c, G.s, path.join(out, `help-${name}.png`), fs);
  const txt = await G.ev(`(()=>{const w=document.querySelector('[data-role^=window-help],[data-role=window-help]')||document.body;return w.innerText})()`);
  await fs.writeFile(path.join(out, `help-${name}.private.txt`), `# ${it.text}\n` + txt);
}
c.close(); process.exit(0);

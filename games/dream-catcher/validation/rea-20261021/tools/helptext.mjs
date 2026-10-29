// node helptext.mjs OUT.json -- open each How To Play section by its visible title (touch) and record its text (read-only)
import fs from 'node:fs/promises';
import { connect, attachGame, mouse, sleep } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const titles = ['Game Objective', 'Game Rules', 'Payouts', 'Return to Player', 'Place Bets'];
const out = {};
for (const t of titles) {
  G.off = await G.offset();
  const p = await G.ev(`(()=>{const e=[...document.querySelectorAll('*')].filter(e=>e.children.length===0&&e.textContent.trim()===${JSON.stringify(t)}).find(e=>e.getBoundingClientRect().width>0);if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
  if (!p) { out[t] = null; continue; }
  await mouse(c, G.s, p[0] + G.off.x, p[1] + G.off.y, { touch: true }); await sleep(1500);
  out[t] = await G.ev(`(()=>{const d=[...document.querySelectorAll('[data-role]')].filter(e=>/help|drawer-content|menu-screen/.test(e.dataset.role)&&e.getBoundingClientRect().width>0).sort((a,b)=>b.innerText.length-a.innerText.length)[0];return d?d.innerText.replace(/[\\u2066-\\u2069\\u202f]/g,''):null})()`);
}
await fs.writeFile(process.argv[2], JSON.stringify(out, null, 1));
for (const [k, v] of Object.entries(out)) console.log('==', k, (v || '').length);
c.close(); process.exit(0);

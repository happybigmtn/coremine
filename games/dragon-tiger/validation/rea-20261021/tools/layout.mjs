// node layout.mjs OUTDIR NAME [--deal] -- layout metrics of the live game frame (read-only): every visible
// data-role box with its text, font size/weight/family, letter spacing, colour and background; the canvas
// rectangle and drawing-buffer size; a still. With --deal it books $1 Dragon (chip and spot from LAYOUT_JSON
// via the round driver's conventions), deals once and repeats the capture while the result tile is up.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, screenshot, emulate } from './cdp.mjs';
const [out, name, ...flags] = process.argv.slice(2); await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c); await emulate(c, [G.s], process.env.EMU || '');
const dump = () => G.ev(`(()=>{const NO=/^(roadItem|speaker|cross|first-stripe|second-stripe|svg|path)$/;const rows=[];
 for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(r.width<=0||r.height<=0||r.right<0||r.left>innerWidth||r.bottom<0||r.top>innerHeight||NO.test(e.dataset.role))continue;
  const cs=getComputedStyle(e);rows.push({role:e.dataset.role,box:[r.x,r.y,r.width,r.height].map(v=>Math.round(v*10)/10),text:(e.children.length?'':(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').trim().slice(0,40)),font:cs.fontSize+' '+cs.fontWeight+' '+cs.fontFamily.split(',')[0],ls:cs.letterSpacing,color:cs.color,bg:cs.backgroundColor==='rgba(0, 0, 0, 0)'?null:cs.backgroundColor,radius:cs.borderRadius==='0px'?null:cs.borderRadius,op:cs.opacity})}
 const cv=document.querySelector('canvas');const cr=cv.getBoundingClientRect();
 return {viewport:[innerWidth,innerHeight,devicePixelRatio],canvas:{css:[cr.x,cr.y,cr.width,cr.height],buffer:[cv.width,cv.height]},rows}})()`, 30000);
const P = async (x, y) => { G.off = await G.offset(); return [x + G.off.x, y + G.off.y]; };
const res = { name, idle: await dump() }; await screenshot(c, G.s, path.join(out, `${name}-idle.png`), fs);
if (flags.includes('--deal')) {
  const L = JSON.parse(await fs.readFile(process.env.LAYOUT_JSON, 'utf8'))[name];
  const cr = res.idle.canvas.css; const tx = (p) => L.frac ? (p.length === 3 ? [cr[0] + p[0] * cr[2], cr[1] + cr[3] - p[2]] : [cr[0] + p[0] * cr[2], cr[1] + p[1] * cr[3]]) : p;
  await mouse(c, G.s, ...(await P(...tx(L.chip)))); await sleep(500); await mouse(c, G.s, ...(await P(...tx(L.bets.dragon)))); await sleep(900);
  res.booked = await dump(); await screenshot(c, G.s, path.join(out, `${name}-booked.png`), fs);
  const d = await G.ev(`(()=>{const e=document.querySelector('[data-role=spin-button]');const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);
  await mouse(c, G.s, ...(await P(...d)));
  for (let k = 0; k < 150 && !(await G.ev(`!!document.querySelector('[data-role=game-result-winner]')`)); k++) await sleep(50);
  await sleep(500); res.result = await dump(); await screenshot(c, G.s, path.join(out, `${name}-result.png`), fs);
  await sleep(1500); await screenshot(c, G.s, path.join(out, `${name}-result-late.png`), fs);
}
await fs.writeFile(path.join(out, `${name}-layout.json`), JSON.stringify(res, null, 1));
console.log(name, res.idle.viewport, res.idle.canvas, res.idle.rows.length, res.result ? res.result.rows.length : '-'); c.close(); process.exit(0);

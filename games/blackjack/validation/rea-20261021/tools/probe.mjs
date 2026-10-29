// node probe.mjs OUT NAME -- screenshot + visible data-role boxes/texts of the game frame (read-only)
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, screenshot } from './cdp.mjs';
const [out, name] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const d = await G.ev(`(()=>{const R=[];for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0&&r.right>0&&r.bottom>0&&r.left<innerWidth&&r.top<innerHeight))continue;const cs=getComputedStyle(e);if(cs.visibility==='hidden'||+cs.opacity<0.05)continue;R.push({role:e.dataset.role,tag:e.tagName,text:(e.innerText||'').replace(/\\s+/g,' ').trim().slice(0,60),x:Math.round(r.x),y:Math.round(r.y),w:Math.round(r.width),h:Math.round(r.height),dis:e.disabled||e.getAttribute('aria-disabled')||undefined,font:cs.fontSize+' '+cs.fontWeight})}const cv=document.querySelector('canvas');const cr=cv&&cv.getBoundingClientRect();return {w:innerWidth,h:innerHeight,dpr:devicePixelRatio,canvas:cv&&{x:cr.x,y:cr.y,w:cr.width,h:cr.height,bw:cv.width,bh:cv.height},text:document.body.innerText.slice(0,3000),roles:R}})()`);
d.off = G.off;
await fs.writeFile(path.join(out, name + '.json'), JSON.stringify(d, null, 1));
await screenshot(c, G.s, path.join(out, name + '.png'), fs);
console.log(JSON.stringify({ w: d.w, h: d.h, canvas: d.canvas, off: G.off, n: d.roles.length }));
console.log(d.roles.filter(r => !/^(svg|path|icon)/.test(r.role)).map(r => `${r.role}[${r.x},${r.y},${r.w}x${r.h}] ${r.text}`).join('\n').slice(0, 6000));
c.close(); process.exit(0);

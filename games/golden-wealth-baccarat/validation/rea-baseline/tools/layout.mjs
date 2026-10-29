// node layout.mjs OUT.json -- read-only dump of the HUD layout: every visible data-role box (page CSS px, with the
// game frame's offset added), the canvas size, viewport and DPR. Text is kept only for short labels (<= 40 chars).
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const d = await G.ev(`(()=>{const on=e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.bottom>0&&r.top<innerHeight};
 const op=e=>{let o=1;for(let n=e;n&&n.nodeType===1;n=n.parentElement){const s=getComputedStyle(n);if(s.display==='none'||s.visibility==='hidden')return 0;o*=+s.opacity}return o};
 const out=[];for(const e of document.querySelectorAll('[data-role]')){if(!on(e)||op(e)<0.05)continue;const r=e.getBoundingClientRect();const cs=getComputedStyle(e);
  const t=(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').replace(/\\s+/g,' ').trim();
  out.push({role:e.dataset.role,box:[r.x,r.y,r.width,r.height].map(v=>Math.round(v*10)/10),text:t.length<=40?t:null,font:cs.fontSize+' '+cs.fontWeight+' '+cs.fontFamily.split(',')[0],color:cs.color,bg:cs.backgroundColor,radius:cs.borderRadius})}
 const cv=document.querySelector('canvas');const cr=cv.getBoundingClientRect();
 return {viewport:[innerWidth,innerHeight],dpr:devicePixelRatio,canvas:{css:[cr.x,cr.y,cr.width,cr.height].map(Math.round),backing:[cv.width,cv.height]},roles:out}})()`);
d.frameOffset = G.off;
d.page = await G.evPage(`({viewport:[innerWidth,innerHeight],dpr:devicePixelRatio})`);
await fs.writeFile(process.argv[2], JSON.stringify(d, null, 1));
console.log('roles', d.roles.length, 'canvas', JSON.stringify(d.canvas), 'off', JSON.stringify(G.off));
c.close(); process.exit(0);

// node roles.mjs OUT.json -- read-only dump of the game frame's visible data-role elements (boxes, text)
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const g = await attachGame(c);
const r = await g.ev(`(()=>{const out=[];for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0))continue;const cs=getComputedStyle(e);if(cs.visibility==='hidden'||cs.display==='none')continue;out.push({role:e.dataset.role,tag:e.tagName.toLowerCase(),x:Math.round(r.x),y:Math.round(r.y),w:Math.round(r.width),h:Math.round(r.height),op:cs.opacity,font:cs.fontSize+' '+cs.fontWeight+' '+cs.fontFamily.split(',')[0],txt:(e.children.length?'':(e.textContent||'')).trim().slice(0,60)})}return {w:innerWidth,h:innerHeight,dpr:devicePixelRatio,n:out.length,out}})()`);
await fs.writeFile(process.argv[2], JSON.stringify({ off: g.off, ...r }, null, 1));
const seen = new Set(); for (const e of r.out) if (!seen.has(e.role)) { seen.add(e.role); }
console.log(r.w, r.h, r.n, [...seen].join(' '));
c.close(); process.exit(0);

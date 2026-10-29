// node roles.mjs [OUT.json] -- every visible data-role in the game document: first box, count, text, computed type (read-only)
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const r = await G.ev(`(()=>{const m=new Map();for(const e of document.querySelectorAll('[data-role]')){const b=e.getBoundingClientRect();if(!(b.width>0&&b.height>0&&b.right>0&&b.bottom>0&&b.left<innerWidth&&b.top<innerHeight))continue;const k=e.dataset.role;if(m.has(k)){m.get(k).n++;continue}const cs=getComputedStyle(e);m.set(k,{role:k,n:1,box:[b.x,b.y,b.width,b.height].map(Math.round),text:(e.innerText||'').replace(/\\s+/g,' ').trim().slice(0,60),font:cs.fontFamily.split(',')[0]+' '+cs.fontSize+' '+cs.fontWeight,color:cs.color,bg:cs.backgroundColor,op:cs.opacity})}return {w:innerWidth,h:innerHeight,roles:[...m.values()]}})()`);
if (process.argv[2]) await fs.writeFile(process.argv[2], JSON.stringify(r, null, 1));
for (const x of r.roles) if (!/^(roadItem|roadItemColor|button-content|base-border|mid-|icon-wrapper|svg|path)/.test(x.role)) console.log(x.role, x.n, JSON.stringify(x.box), x.text.slice(0, 40));
c.close(); process.exit(0);

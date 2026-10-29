// node layout.mjs OUT.json -- read-only: viewport, canvas box and the box, font size/weight and text of every visible
// data-role HUD element (no roads cells), for the layout grid.
import fs from 'node:fs/promises'; import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const r = await G.ev(`(()=>{const skip=/^(roadItem|roadItemColor|svg|path|icon-wrapper|base-border|mid-border-base|mid-fill|button-content|scrollable|scrollable-wrapper)$/;
const out={viewport:{w:innerWidth,h:innerHeight,dpr:devicePixelRatio},canvas:[...document.querySelectorAll('canvas')].map(c=>{const b=c.getBoundingClientRect();return {x:b.x,y:b.y,w:b.width,h:b.height,pw:c.width,ph:c.height}}),roles:[]};
const seen={};for(const e of document.querySelectorAll('[data-role]')){const role=e.dataset.role;if(skip.test(role))continue;const b=e.getBoundingClientRect();if(b.width<=0||b.height<=0||b.bottom<0||b.top>innerHeight)continue;seen[role]=(seen[role]||0)+1;if(seen[role]>2)continue;const cs=getComputedStyle(e);
out.roles.push({role,x:Math.round(b.x),y:Math.round(b.y),w:Math.round(b.width),h:Math.round(b.height),font:cs.fontSize+' '+cs.fontWeight+' '+cs.fontFamily.split(',')[0],color:cs.color,bg:cs.backgroundColor,text:(e.children.length<4?(e.innerText||'').replace(/[\\u2066-\\u2069]/g,'').replace(/\\s+/g,' ').slice(0,40):'')})}return out})()`, 20000);
await fs.writeFile(process.argv[2], JSON.stringify(r, null, 1)); console.log(r.viewport, r.canvas, r.roles.length);
c.close(); process.exit(0);

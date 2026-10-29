// node layout.mjs OUT_PREFIX -- read-only layout record of the game frame: every visible data-role box (CSS px of the
// game document, plus the frame offset in the page), its text, computed font size/weight/letter-spacing/colour and
// background, the canvas box and backing size; plus a PNG of the page. Writes OUT_PREFIX.layout.json and .png.
import fs from 'node:fs/promises';
import { connect, attachGame, screenshot } from './cdp.mjs';
const out = process.argv[2];
const c = await connect(); const G = await attachGame(c);
const rec = await G.ev(`(()=>{const onS=r=>r.width>0&&r.height>0&&r.right>0&&r.bottom>0&&r.left<innerWidth&&r.top<innerHeight;
 const eff=e=>{let op=1,n=e;for(let i=0;n&&n.nodeType===1&&i<14;i++,n=n.parentElement){const cs=getComputedStyle(n);if(cs.display==='none'||cs.visibility==='hidden')return 0;op*=+cs.opacity}return op};
 const roles=[...document.querySelectorAll('[data-role]')].map(e=>{const r=e.getBoundingClientRect();if(!onS(r)||eff(e)<0.05)return null;const cs=getComputedStyle(e);
  const own=[...e.childNodes].filter(n=>n.nodeType===3).map(n=>n.textContent).join('').trim();
  return {role:e.dataset.role,box:[r.x,r.y,r.width,r.height].map(v=>Math.round(v*10)/10),text:(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').replace(/\\s+/g,' ').trim().slice(0,60),own:own.slice(0,40),font:{size:cs.fontSize,weight:cs.fontWeight,family:cs.fontFamily.slice(0,40),spacing:cs.letterSpacing,transform:cs.textTransform},color:cs.color,bg:cs.backgroundColor!=='rgba(0, 0, 0, 0)'?cs.backgroundColor:null,radius:cs.borderRadius!=='0px'?cs.borderRadius:null,opacity:Math.round(eff(e)*100)/100}}).filter(Boolean);
 const cv=[...document.querySelectorAll('canvas')].map(c=>{const r=c.getBoundingClientRect();return {box:[r.x,r.y,r.width,r.height],backing:[c.width,c.height]}});
 return {viewport:[innerWidth,innerHeight],dpr:devicePixelRatio,canvas:cv,roles}})()`);
rec.frame_offset = G.off; rec.page = await G.evPage(`({w:innerWidth,h:innerHeight})`);
await fs.writeFile(out + '.layout.json', JSON.stringify(rec, null, 0));
await screenshot(c, G.s, out + '.png', fs);
console.log('roles', rec.roles.length, 'viewport', rec.viewport, 'canvas', JSON.stringify(rec.canvas));
c.close(); process.exit(0);

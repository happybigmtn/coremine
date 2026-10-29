// node layout.mjs OUT.json [OUT.png] -- read-only HUD metrics of the game frame: every visible data-role's box
// (CSS px of the game document, plus the frame's offset in the page) and, for text-bearing roles, the
// computed type (font family, size, weight, letter spacing, colour, text transform) and the backgrounds.
import fs from 'node:fs/promises';
import { connect, attachGame, screenshot } from './cdp.mjs';
const [outJson, outPng] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
G.off = await G.offset();
const data = await G.ev(`(()=>{
  const vis=e=>{const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0&&r.right>0&&r.bottom>0&&r.left<innerWidth&&r.top<innerHeight))return false;let n=e;for(let i=0;n&&n.nodeType===1&&i<14;i++,n=n.parentElement){const cs=getComputedStyle(n);if(cs.display==='none'||cs.visibility==='hidden'||+cs.opacity<0.05)return false}return true};
  const out=[];
  for(const e of document.querySelectorAll('[data-role]')){
    if(!vis(e))continue; const r=e.getBoundingClientRect(); const cs=getComputedStyle(e);
    const own=[...e.childNodes].some(n=>n.nodeType===3&&n.textContent.trim());
    const rec={role:e.dataset.role,box:[r.x,r.y,r.width,r.height].map(v=>Math.round(v*10)/10)};
    const t=(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').trim(); if(t&&t.length<=40)rec.text=t;
    if(own||(t&&e.children.length===0)){rec.font={family:cs.fontFamily,size:cs.fontSize,weight:cs.fontWeight,spacing:cs.letterSpacing,transform:cs.textTransform,color:cs.color,lineHeight:cs.lineHeight}}
    if(cs.backgroundColor&&cs.backgroundColor!=='rgba(0, 0, 0, 0)')rec.bg=cs.backgroundColor;
    if(cs.backgroundImage&&cs.backgroundImage!=='none')rec.bgImage=cs.backgroundImage.slice(0,160);
    if(cs.borderRadius&&cs.borderRadius!=='0px')rec.radius=cs.borderRadius;
    if(cs.borderTopWidth!=='0px')rec.border=cs.borderTopWidth+' '+cs.borderTopColor;
    out.push(rec);
  }
  const cv=[...document.querySelectorAll('canvas')].map(c=>{const r=c.getBoundingClientRect();return {w:c.width,h:c.height,box:[r.x,r.y,r.width,r.height]}});
  return {viewport:[innerWidth,innerHeight,devicePixelRatio],canvas:cv,roles:out};
})()`, 30000);
data.frameOffset = G.off;
await fs.writeFile(outJson, JSON.stringify(data, null, 1));
if (outPng) await screenshot(c, G.s, outPng, fs);
console.log('roles', data.roles.length, 'viewport', data.viewport, 'offset', G.off);
c.close(); process.exit(0);

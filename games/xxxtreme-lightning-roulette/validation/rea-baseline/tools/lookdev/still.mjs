// node still.mjs OUTDIR NAME  -- named still: PNG of the viewport plus a read-only
// DOM layout record (every visible data-role box, type and colour) of the game
// frame and the wrapper page, with page-coordinate boxes.
import fs from 'node:fs/promises'; import path from 'node:path'; import { createHash } from 'node:crypto';
import { attachGame } from './game.mjs';
import { evalIn } from './cdp.mjs'; import { epoch } from '../cdp.mjs';
const [out, name] = process.argv.slice(2);
const G = await attachGame();
await G.c.send('Page.bringToFront', {}, G.s);
if (!process.env.KEEP_POINTER) { await G.c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 600, y: 20 }, G.s); await G.sleep(600); }
const o = await G.offset();
const STYLE = `const st=e=>{const c=getComputedStyle(e);return {font:c.fontFamily,size:c.fontSize,weight:c.fontWeight,tracking:c.letterSpacing,line:c.lineHeight,transform:c.textTransform,color:c.color,bg:c.backgroundColor,bgimg:c.backgroundImage==='none'?null:c.backgroundImage.slice(0,160),border:c.borderTopWidth+' '+c.borderTopStyle+' '+c.borderTopColor,radius:c.borderTopLeftRadius,opacity:c.opacity,shadow:c.boxShadow==='none'?null:c.boxShadow.slice(0,120)}};`;
const game = await G.ev(`(()=>{${STYLE}const vis=e=>{const r=e.getBoundingClientRect();const c=getComputedStyle(e);return r.width>0&&r.height>0&&c.visibility!=='hidden'&&c.display!=='none'};
 const els=[...document.querySelectorAll('[data-role]')].filter(vis).map(e=>{const r=e.getBoundingClientRect();return {role:e.dataset.role,tag:e.tagName,cls:(e.className&&e.className.baseVal===undefined?e.className:'').toString().slice(0,80),text:(e.innerText||'').trim().slice(0,80).replace(/\\n/g,' | '),box:[r.x+${o.x},r.y+${o.y},r.width,r.height].map(v=>Math.round(v*10)/10),style:st(e)}});
 const texts=[];const w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);let n;while((n=w.nextNode())&&texts.length<400){const t=n.textContent.trim();if(!t)continue;const e=n.parentElement;if(!vis(e))continue;const rg=document.createRange();rg.selectNodeContents(n);const r=rg.getBoundingClientRect();if(!r.width)continue;const c=getComputedStyle(e);texts.push({text:t.slice(0,40),box:[r.x+${o.x},r.y+${o.y},r.width,r.height].map(v=>Math.round(v*10)/10),font:c.fontFamily.split(',')[0],size:c.fontSize,weight:c.fontWeight,tracking:c.letterSpacing,transform:c.textTransform,color:c.color})}
 const cv=[...document.querySelectorAll('canvas')].map(c=>{const r=c.getBoundingClientRect();return {id:c.id,cls:c.className,backing:[c.width,c.height],box:[r.x+${o.x},r.y+${o.y},r.width,r.height]}});
 const root=getComputedStyle(document.documentElement);const vars={};for(const k of ['--rem-migration-size','--root-size','--recentNumberSize']) vars[k]=root.getPropertyValue(k);
 return {viewport:{w:innerWidth,h:innerHeight,dpr:devicePixelRatio},canvases:cv,vars,elements:els,texts}})()`, 20000);
const wrapper = await evalIn(G.c, G.s, `(()=>{${STYLE}return {viewport:{w:innerWidth,h:innerHeight,dpr:devicePixelRatio,scrollW:document.documentElement.scrollWidth,scrollH:document.documentElement.scrollHeight},iframe:(()=>{const r=document.querySelector('iframe').getBoundingClientRect();return [r.x,r.y,r.width,r.height]})(),
 elements:[...document.body.querySelectorAll('*')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&e.tagName!=='IFRAME'&&e.children.length<6}).slice(0,40).map(e=>{const r=e.getBoundingClientRect();return {tag:e.tagName,cls:String(e.className).slice(0,60),text:(e.innerText||'').trim().slice(0,40),box:[r.x,r.y,r.width,r.height],style:st(e)}})}})()`);
const png = Buffer.from(await G.shot(), 'base64'); const shotEpoch = epoch();
console.log(`SHOT_EPOCH ${shotEpoch}`);  // the frame's time, read by ../still-time.mjs
await fs.mkdir(path.join(out, 'stills'), { recursive: true });
const file = path.join(out, 'stills', name + '.png');
await fs.writeFile(file, png);
const rec = { name, at: new Date().toISOString(), shot_epoch_ms: shotEpoch, png: { file: path.basename(file), sha256: createHash('sha256').update(png).digest('hex'), bytes: png.length }, frame_offset: o, game, wrapper };
await fs.writeFile(path.join(out, 'stills', name + '.layout.json'), JSON.stringify(rec, null, 1));
console.log(name, rec.png.sha256.slice(0, 12), 'elements', game.elements.length, 'canvas', JSON.stringify(game.canvases), 'viewport', JSON.stringify(game.viewport), 'wrapper', JSON.stringify(wrapper.viewport));
G.c.close(); process.exit(0);

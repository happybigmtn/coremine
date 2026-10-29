// node layout.mjs OUT.json [OUT.png] -- read-only HUD layout record: every visible data-role box of interest
// (page CSS px), its computed font size/weight/colour, the canvas box and backing size, the viewport.
import fs from 'node:fs/promises';
import { connect, attachGame, sleep, screenshot } from './cdp.mjs';
const [out, png] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 300, y: 200 }, G.s); await sleep(2500);
const KEEP = /^(balance-label|balance-label-value|balance-value|balance-label-one-line|total-bet-label|total-bet-label-value|total-bet-value|total-bet-title|spin-button|chip|selected-chip|undo-button|double-button|repeat-button|craps-menu-button|menu-button|volume-button|settings-button|help-button|fullscreen-button|roll-history|mobile-roll-history|results|result-box|my-numbers|my-number|table-name|table-limits|game-3D-canvas|winning-message-wrapper|winning-total|win-amount|bottom-right-button-container|chip-stack)$/;
const rec = await G.ev(`(()=>{const o=[];for(const e of document.querySelectorAll('[data-role]')){const r=e.getBoundingClientRect();if(!(r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.top<innerHeight))continue;if(!${KEEP}.test(e.dataset.role))continue;const cs=getComputedStyle(e);o.push({role:e.dataset.role,text:(e.innerText||'').replace(/[\\u2066-\\u2069]/g,'').slice(0,24),box:[r.x,r.y,r.width,r.height].map(v=>Math.round(v*10)/10),font:cs.fontSize+' '+cs.fontWeight,color:cs.color})}const cv=document.querySelector('canvas');const cr=cv.getBoundingClientRect();return {viewport:[innerWidth,innerHeight,devicePixelRatio],canvas:{box:[cr.x,cr.y,cr.width,cr.height],backing:[cv.width,cv.height]},roles:o}})()`);
rec.frameOffset = G.off;
await fs.writeFile(out, JSON.stringify(rec, null, 1));
if (png) await screenshot(c, G.s, png, fs);
console.log('roles', rec.roles.length, 'viewport', rec.viewport, 'canvas', JSON.stringify(rec.canvas));
c.close(); process.exit(0);

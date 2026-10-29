// node peek.mjs OUT.png  -- screenshot the game page and list iframe geometry (read-only)
import fs from 'node:fs/promises';
import { connect, attachGame, screenshot } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log(await G.evPage(`JSON.stringify({w:innerWidth,h:innerHeight,sy:scrollY,ifr:[...document.querySelectorAll('iframe')].map(f=>{const r=f.getBoundingClientRect();return [f.src.slice(0,60),r.x,r.y,r.width,r.height]})})`));
if (G.ctx) console.log('game ctx', await G.ev(`JSON.stringify({w:innerWidth,h:innerHeight,dpr:devicePixelRatio,canv:[...document.querySelectorAll('canvas')].map(c=>[c.id,c.width,c.height])})`));
if (process.argv[2]) await screenshot(c, G.s, process.argv[2], fs);
c.close(); process.exit(0);

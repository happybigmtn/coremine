// node obstest.mjs MS -- install the observer, wait, print a summary of what it logged, then remove it
import fs from 'node:fs/promises';
import { connect, attachGame, sleep } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log(await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8')));
await sleep(+(process.argv[2] || 1500));
const d = await G.ev('(()=>{const d=window.__lb.drain();const b=window.__lb.base;window.__lb.stop();return {b,d}})()', 20000);
console.log('base', d.b, 'log', d.d.log.length, 'frames', d.d.ft.length);
for (const x of d.d.log.filter(x => x[1] === 'error' || x[1] === 'cam' || x[1] === 'camTarget' || x[1].startsWith('m:')).slice(0, 60)) console.log(x[1], String(x[2]).slice(0, 150));
c.close(); process.exit(0);

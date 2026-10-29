// node explore-round.mjs OUTDIR -- discovery: $1 on Dragon and $1 on Tiger, DEAL, observe 16 s; screenshots every 500 ms.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out] = process.argv.slice(2); await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const inputs = []; const tap = async (label, x, y) => { inputs.push({ t: epoch(), label, x, y }); await mouse(c, G.s, x, y); };
await tap('chip-1', 625, 802); await sleep(500);
await tap('bet-dragon', 380, 620); await sleep(600);
await tap('bet-tiger', 1060, 620); await sleep(800);
await screenshot(c, G.s, path.join(out, 'booked.png'), fs);
await tap('deal', 720, 827);
const shots = [];
for (let i = 0; i < 32; i++) { const t = epoch(); await screenshot(c, G.s, path.join(out, `s${String(i).padStart(2, '0')}.png`), fs); shots.push(t); await sleep(380); }
const d = await G.ev('window.__dtrea.drain()', 20000);
await fs.writeFile(path.join(out, 'explore.json'), JSON.stringify({ inputs, shots, log: d.log, nft: d.ft.length }, null, 0));
console.log('frames', d.ft.length, 'log', d.log.length); c.close(); process.exit(0);

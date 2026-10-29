// node peek.mjs OUT.png [js-expression-in-game-frame] -- screenshot the game tab and optionally evaluate a read-only expression in the game frame.
import fs from 'node:fs/promises';
import { connect, attachGame, screenshot } from './cdp.mjs';
import { emulate } from './cdp.mjs';
const [out, expr] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
await emulate(c, [G.s], process.env.EMU || '');
if (out && out !== '-') await screenshot(c, G.s, out, fs);
console.log(JSON.stringify({ page: G.page.url.replace(/\?.*/, ''), ctx: G.ctx, off: G.off }));
if (expr) console.log(JSON.stringify(await G.ev(expr, 20000), null, 1));
c.close(); process.exit(0);

// node shot.mjs OUT.png -- screenshot of the game tab (read-only)
import fs from 'node:fs/promises'; import { connect, attachGame, screenshot } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
await screenshot(c, G.s, process.argv[2], fs);
console.log(JSON.stringify({ off: G.off, ctx: G.ctx, frame: G.g !== G.s }));
c.close(); process.exit(0);

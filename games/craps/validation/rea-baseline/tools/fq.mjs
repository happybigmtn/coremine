// node fq.mjs EXPR -- evaluate EXPR in the game frame (canvas context if found), read-only queries
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log('ctx', G.ctx, 'off', JSON.stringify(G.off));
console.log(await G.ev(process.argv[2], 30000)); c.close(); process.exit(0);

// node q.mjs EXPR  -- evaluate a read-only expression in the game context
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log(JSON.stringify(await G.ev(process.argv[2], 30000)));
c.close(); process.exit(0);

// node q.mjs 'EXPRESSION' -- evaluate a read-only expression in the game frame and print the result
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const r = await G.ev(process.argv[2], 20000); console.log(typeof r === 'string' ? r : JSON.stringify(r, null, 1));
c.close(); process.exit(0);

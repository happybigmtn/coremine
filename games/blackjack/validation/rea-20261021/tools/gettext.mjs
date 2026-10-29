// node gettext.mjs ROLE OUTFILE -- innerText of the first [data-role=ROLE] in the game frame (read-only)
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const [role, out] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
const t = await G.ev(`(()=>{const e=document.querySelector('[data-role="${role}"]');return e?e.innerText:null})()`);
await fs.writeFile(out, t || ''); console.log((t || '').length);
c.close(); process.exit(0);

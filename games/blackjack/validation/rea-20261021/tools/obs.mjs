// node obs.mjs install | drain OUTFILE | state
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const [cmd, out] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
if (cmd === 'install') console.log(await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8')));
else if (cmd === 'state') console.log(JSON.stringify(await G.ev('window.__bj&&window.__bj.state()'), null, 1));
else if (cmd === 'drain') { const d = await G.ev('window.__bj.drain()', 20000); await fs.appendFile(out, d.log.map(x => JSON.stringify(x)).join('\n') + '\n'); console.log(d.log.filter(x => x[1] !== 'roles').map(x => `${(x[0] % 1e5).toFixed(0)} ${x[1]}=${x[2]}`).join('\n')); }
c.close(); process.exit(0);

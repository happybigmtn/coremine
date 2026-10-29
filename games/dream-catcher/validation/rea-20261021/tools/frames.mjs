// node frames.mjs -- list frames and the body text summary of the game frame (read-only)
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log('ctx', G.ctx, 'off', JSON.stringify(G.off));
console.log(await G.evPage(`JSON.stringify([...document.querySelectorAll('iframe')].map(f=>f.src.slice(0,80)))`));
const { targetInfos } = await c.send('Target.getTargets');
console.log(targetInfos.filter(t=>t.type==='iframe').map(t=>t.url.slice(0,100)).join('\n'));
c.close(); process.exit(0);

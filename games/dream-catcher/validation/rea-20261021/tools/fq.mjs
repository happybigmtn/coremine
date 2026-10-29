// node fq.mjs EXPR -- evaluate a read-only expression in the game frame's default context
import { connect, evaluate } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const f = targetInfos.find(t => t.type === 'iframe' && /evo-games|showcase/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: f.targetId, flatten: true })).sessionId;
console.log(JSON.stringify(await evaluate(c, s, process.argv[2], { ms: 30000 })));
c.close(); process.exit(0);

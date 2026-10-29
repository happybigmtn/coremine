// node q.mjs EXPR -- evaluate in the first page target
import { connect, evaluate } from './cdp.mjs';
const c = await connect(); const { targetInfos } = await c.send('Target.getTargets');
const t = targetInfos.find(t => t.type === 'page'); const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
console.log(t.url, await evaluate(c, s, process.argv[2], { ms: 30000 })); c.close(); process.exit(0);

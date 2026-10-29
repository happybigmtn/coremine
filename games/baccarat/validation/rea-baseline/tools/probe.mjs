// node probe.mjs EXPR -- evaluate a read-only expression in every context of the game frame
import { connect, sleep } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const frame = targetInfos.find(t => t.type === 'iframe' && /evo-games|showcase/.test(t.url)) || targetInfos.find(t => t.type === 'page' && /evo-games|showcase|mobile-game/.test(t.url));
const g = (await c.send('Target.attachToTarget', { targetId: frame.targetId, flatten: true })).sessionId;
const ctxs = []; c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === g) ctxs.push(m.params.context); });
await c.send('Runtime.enable', {}, g); await sleep(600);
for (const x of ctxs) {
  const r = await c.send('Runtime.evaluate', { expression: process.argv[2], contextId: x.id, returnByValue: true, awaitPromise: true }, g).catch(e => ({ e: e.message }));
  console.log(x.id, x.name || '', x.auxData?.type, x.origin, JSON.stringify(r.result?.value ?? r.exceptionDetails?.text ?? r.e).slice(0, process.env.FULL ? 1e9 : 3000));
}
c.close(); process.exit(0);

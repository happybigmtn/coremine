// node ev.mjs EXPR -- evaluate a read-only expression in every context of the game frame target(s)
import { connect, sleep } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe' || t.type === 'page')) {
  const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  const ctxs = []; c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === s) ctxs.push(m.params.context); });
  await c.send('Runtime.enable', {}, s); await sleep(400);
  for (const x of ctxs) {
    const r = await c.send('Runtime.evaluate', { expression: process.argv[2], contextId: x.id, returnByValue: true, awaitPromise: true }, s).catch(e => ({ e: e.message }));
    console.log(t.type, t.url.slice(0, 50), x.origin, x.auxData?.type, JSON.stringify(r.result?.value ?? r.e ?? r.exceptionDetails?.text).slice(0, 1500));
  }
  await c.send('Runtime.disable', {}, s);
}
c.close(); process.exit(0);

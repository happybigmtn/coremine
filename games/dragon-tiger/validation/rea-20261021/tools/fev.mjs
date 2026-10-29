// node fev.mjs EXPR -- evaluate a read-only expression in every context of the showcase/game iframe
import { connect, sleep } from './cdp.mjs';
const expr = process.argv[2];
const c = await connect(); const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe')) {
  const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  const ctxs = []; const off = c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === s) ctxs.push(m.params.context); });
  await c.send('Runtime.enable', {}, s); await sleep(500); off();
  for (const x of ctxs.filter(x => x.auxData?.type === 'default')) {
    const r = await c.send('Runtime.evaluate', { expression: expr, contextId: x.id, returnByValue: true, awaitPromise: true }, s, 30000).catch(e => ({ result: { value: String(e) } }));
    console.log('ctx', x.id, typeof r.result.value === 'string' ? r.result.value : JSON.stringify(r.result.value ?? r.exceptionDetails, null, 1));
  }
  await c.send('Runtime.disable', {}, s);
}
c.close(); process.exit(0);

// node frames.mjs -- list execution contexts in the game OOPIF and what each holds (read-only)
import { connect, sleep } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe' || t.type === 'page')) {
  const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  const ctxs = []; const off = c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === s) ctxs.push(m.params.context); });
  await c.send('Runtime.enable', {}, s); await sleep(500); off();
  for (const x of ctxs) {
    const r = await c.send('Runtime.evaluate', { expression: "JSON.stringify({u:location.origin+location.pathname,c:document.querySelectorAll('canvas').length,f:document.querySelectorAll('iframe').length,r:document.querySelectorAll('[data-role]').length,st:document.readyState,t:document.body&&document.body.innerText.slice(0,80)})", contextId: x.id, returnByValue: true }, s).catch(e => ({ result: { value: String(e) } }));
    console.log(t.type, x.id, x.auxData?.type, x.name || '', r.result.value);
  }
  await c.send('Runtime.disable', {}, s);
}
c.close(); process.exit(0);

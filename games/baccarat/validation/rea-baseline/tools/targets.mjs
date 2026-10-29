import { connect } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos) console.log(t.type, t.attached, t.targetId.slice(0,8), t.url.slice(0, 100));
if (process.argv[2] === '--resume') for (const t of targetInfos) if (['worker','service_worker','shared_worker','iframe'].includes(t.type)) {
  const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  await c.send('Runtime.runIfWaitingForDebugger', {}, s).catch(e => console.log('err', e.message));
  await c.send('Target.detachFromTarget', { sessionId: s }).catch(() => {});
  console.log('resumed', t.type, t.targetId.slice(0,8));
}
c.close(); process.exit(0);

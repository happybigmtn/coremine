// node reload.mjs -- reload the game tab (no auto-attach, nothing paused)
import { connect, sleep } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const p = targetInfos.find(t => t.type === 'page' && /mobile-game/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: p.targetId, flatten: true })).sessionId;
await c.send('Page.reload', {}, s); await sleep(500);
c.close(); process.exit(0);

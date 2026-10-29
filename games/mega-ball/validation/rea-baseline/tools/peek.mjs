// node peek.mjs OUT.png -- screenshot + url/title of every page target (read-only)
import fs from 'node:fs/promises';
import { connect, evaluate, screenshot } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos) console.log(t.type, t.targetId.slice(0,8), t.url.slice(0,120));
const t = targetInfos.find(t => t.type === 'page' && !t.url.startsWith('chrome'));
const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
await c.send('Runtime.runIfWaitingForDebugger', {}, s).catch(()=>{});
if (process.argv[2]) await screenshot(c, s, process.argv[2], fs);
console.log(await evaluate(c, s, `document.title+' | '+document.body.innerText.slice(0,600)`).catch(e=>'eval-fail '+e.message));
c.close(); process.exit(0);

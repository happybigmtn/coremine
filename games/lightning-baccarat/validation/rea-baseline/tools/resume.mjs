// node resume.mjs -- attach to every page/iframe target and release any that wait for a debugger (read-only otherwise)
import { connect, evaluate } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'page' || t.type === 'iframe')) {
  const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  await c.send('Runtime.runIfWaitingForDebugger', {}, s).catch(() => {});
  const st = await evaluate(c, s, `JSON.stringify({rs:document.readyState,canv:document.querySelectorAll('canvas').length,ifr:[...document.querySelectorAll('iframe')].map(f=>f.src.slice(0,80)),txt:document.body?document.body.innerText.slice(0,200):''})`, { ms: 5000 }).catch(e => 'ERR ' + e.message.slice(0, 80));
  console.log(t.type, t.url.slice(0, 60), st);
}
c.close(); process.exit(0);

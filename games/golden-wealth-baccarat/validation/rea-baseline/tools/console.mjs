// node console.mjs SECONDS -- reload the game tab and print console/exception/network-failure events from all frames
import { connect, sleep } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const p = targetInfos.find(t => t.type === 'page' && /mobile-game/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: p.targetId, flatten: true })).sessionId;
c.on(m => {
  if (m.method === 'Runtime.consoleAPICalled') console.log('console', m.params.type, JSON.stringify(m.params.args.map(a => a.value ?? a.description)).slice(0, 300));
  if (m.method === 'Runtime.exceptionThrown') console.log('exception', JSON.stringify(m.params.exceptionDetails).slice(0, 400));
  if (m.method === 'Network.loadingFailed') console.log('netfail', m.params.errorText, m.params.blockedReason || '', m.params.type);
  if (m.method === 'Network.responseReceived' && m.params.response.status >= 400) console.log('http', m.params.response.status, m.params.response.url.slice(0, 120));
  if (m.method === 'Network.requestWillBeSent' && /showcase|evo-games|evolution/.test(m.params.request.url)) console.log('req', m.params.request.url.split('?')[0].slice(0, 120));
  if (m.method === 'Target.attachedToTarget') { const sid = m.params.sessionId; (async () => { await c.send('Runtime.enable', {}, sid).catch(()=>{}); await c.send('Network.enable', {}, sid).catch(()=>{}); await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sid).catch(()=>{}); })(); }
});
await c.send('Runtime.enable', {}, s); await c.send('Network.enable', {}, s);
await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, s);
await c.send('Page.reload', {}, s);
await sleep(+process.argv[2] * 1000);
c.close(); process.exit(0);

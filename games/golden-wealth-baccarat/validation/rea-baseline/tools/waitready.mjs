// node waitready.mjs -- wait until the game frame shows the DEAL/REBET control (reload once if the frame stays empty)
import { connect, attachGame, sleep } from './cdp.mjs';
for (let k = 0; k < 2; k++) {
  for (let i = 0; i < 45; i++) {
    try { const c = await connect(); const G = await attachGame(c); const ok = G.ctx && await G.ev(`!!document.querySelector('[data-role=spin-button-label]')`); c.close(); if (ok) { console.log('ready', k, i); process.exit(0); } } catch {}
    await sleep(1000);
  }
  const c = await connect(); const { targetInfos } = await c.send('Target.getTargets');
  const p = targetInfos.find(t => t.type === 'page' && /mobile-game/.test(t.url));
  const s = (await c.send('Target.attachToTarget', { targetId: p.targetId, flatten: true })).sessionId;
  await c.send('Page.reload', {}, s); console.log('reloaded'); c.close(); await sleep(3000);
}
console.log('not ready'); process.exit(1);

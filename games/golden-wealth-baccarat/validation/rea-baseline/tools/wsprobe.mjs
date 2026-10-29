// node wsprobe.mjs ACTIONS_JSON SECONDS -- run actions while printing websocket frames (both directions) from every
// frame target; long base64/JWT-like strings are redacted before printing; nothing is written to disk.
import { connect, attachGame, mouse, sleep, epoch } from './cdp.mjs';
const [acts, secs = '3'] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
const red = s => s.replace(/eyJ[\w-]+\.[\w-]+\.[\w-]+/g, '<jwt>').replace(/[A-Za-z0-9+/=_-]{40,}/g, '<long>');
const t0 = epoch();
c.on(m => {
  if (m.method === 'Network.webSocketFrameSent' || m.method === 'Network.webSocketFrameReceived') {
    const p = m.params.response.payloadData; if (typeof p !== 'string') return;
    if (process.env.FILTER && !new RegExp(process.env.FILTER).test(p)) return;
    console.log(Math.round(epoch() - t0), m.method.endsWith('Sent') ? '>>' : '<<', red(p).slice(0, +(process.env.MAXLEN || 600)));
  }
});
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe' || t.type === 'page')) {
  const s = t.targetId === G.page.targetId ? G.s : (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  await c.send('Network.enable', {}, s).catch(() => {});
}
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
for (const a of JSON.parse(acts)) {
  if (a.click) { console.log(Math.round(epoch() - t0), 'CLICK', a.click); await mouse(c, G.s, a.click[0], a.click[1], { touch: !!process.env.TOUCH }); }
  else if (a.role) { const p = await roleXY(a.role); console.log(Math.round(epoch() - t0), 'ROLE', a.role, p); if (p) await mouse(c, G.s, p[0], p[1], { touch: !!process.env.TOUCH }); }
  else if (a.key) { console.log(Math.round(epoch() - t0), 'KEY', a.key); await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk, modifiers: a.mod || 0 }, G.s); if (a.hold) await sleep(a.hold); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk, modifiers: a.mod || 0 }, G.s); }
  else if (a.wait) await sleep(a.wait);
}
await sleep(+secs * 1000);
console.log('balance', await G.ev(`document.querySelector('[data-role=balance-label-value]').innerText`), 'total', await G.ev(`document.querySelector('[data-role=total-bet-label-value]').innerText`));
c.close(); process.exit(0);

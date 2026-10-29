// node surf.mjs OUTDIR STEPS_JSON -- attributable surface exploration (hover, tooltips, undo, double, rebet, keys,
// refusals, free hand, shuffle, roads). Steps: {move:[x,y]} {click:[x,y],hold?} {role} {key,code?,vk?,mod?,hold?}
// {wait} {shot:name} {text:1} {note:"..."}. Logs every step with epoch time, client log events (types/actions only)
// and the visible text of transient UI (tooltips, notifications, bubbles, banners) to OUTDIR/surf.jsonl.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, steps] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const rows = []; const log = (o) => { const r = { t: epoch(), ...o }; rows.push(r); console.log(JSON.stringify(r).slice(0, 300)); };
const red = s => s.replace(/eyJ[\w-]+\.[\w-]+\.[\w-]+/g, '<jwt>').replace(/[A-Za-z0-9+/=_-]{40,}/g, '<long>');
c.on(m => {
  if (m.method !== 'Network.webSocketFrameSent' && m.method !== 'Network.webSocketFrameReceived') return;
  const p = m.params.response.payloadData; if (typeof p !== 'string' || /metrics\.p[io]ng|chat\./.test(p)) return;
  let j; try { j = JSON.parse(p); } catch { return; }
  const pl = j.payload || {};
  if (pl.log) { const v = pl.log.value || {}; log({ ws: pl.log.type, action: v.action, button: v.buttonName, bets: v.bets, codes: v.codes, reason: v.reason, error: v.error, message: v.message && String(v.message).slice(0, 120) }); }
  else if (pl.type) log({ ws: pl.type, body: red(JSON.stringify(pl.details ?? pl.args ?? null)).slice(0, 400) });
});
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'iframe' || t.type === 'page')) {
  const s = t.targetId === G.page.targetId ? G.s : (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
  await c.send('Network.enable', {}, s).catch(() => {});
}
const touch = !!(process.env.METRICS && +process.env.METRICS.split(',')[3]);
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p=>p&&[p[0]+G.off.x,p[1]+G.off.y]);
const TEXT = `(()=>{const on=e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&r.right>0&&r.left<innerWidth&&r.bottom>0&&r.top<innerHeight};const op=e=>{let o=1;for(let n=e;n&&n.nodeType===1;n=n.parentElement){const s=getComputedStyle(n);if(s.display==='none'||s.visibility==='hidden')return 0;o*=+s.opacity}return o};return [...document.querySelectorAll('[data-role]')].filter(e=>/tooltip|notif|message|bubble|toast|error|limit|warning|popup|banner|result|insufficient|skip|cut|shuffl|history|win/i.test(e.dataset.role)&&on(e)&&op(e)>0.05&&(e.innerText||'').trim()).map(e=>{const r=e.getBoundingClientRect();return [e.dataset.role,(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').replace(/\\s+/g,' ').trim().slice(0,160),[r.x,r.y,r.width,r.height].map(Math.round)]}).filter((x,i,a)=>a.findIndex(y=>y[1]===x[1])===i).slice(0,25)})()`;
const state = () => G.ev(`(()=>{const t=s=>{const e=document.querySelector('[data-role='+s+']');return e?(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').trim():null};return {balance:t('balance-label-value')||t('balance-value'),total:t('total-bet-label-value')||t('total-bet-value'),spin:t('spin-button-label')}})()`);
for (const a of JSON.parse(steps)) {
  G.off = await G.offset();
  if (a.note) log({ note: a.note });
  if (a.move) { await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a.move[0], y: a.move[1] }, G.s); log({ step: 'move', at: a.move }); }
  else if (a.click) { log({ step: 'click', at: a.click, hold: a.hold }); await mouse(c, G.s, a.click[0], a.click[1], { hold: a.hold, touch }); }
  else if (a.role) { const p = await roleXY(a.role); log({ step: 'role', role: a.role, at: p, hold: a.hold }); if (p) { if (a.hover) await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1] }, G.s); else await mouse(c, G.s, p[0], p[1], { hold: a.hold, touch }); } }
  else if (a.key) { log({ step: 'key', key: a.key, mod: a.mod, hold: a.hold });
    const k = { key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk, modifiers: a.mod || 0 };
    await c.send('Input.dispatchKeyEvent', { type: 'keyDown', ...k, text: a.text }, G.s); if (a.hold) { for (let i = 0; i < a.hold / 100; i++) { await sleep(100); await c.send('Input.dispatchKeyEvent', { type: 'keyDown', ...k, autoRepeat: true }, G.s); } } await c.send('Input.dispatchKeyEvent', { type: 'keyUp', ...k }, G.s); }
  else if (a.wait) await sleep(a.wait);
  if (a.shot) { await screenshot(c, G.s, path.join(out, a.shot + '.png'), fs); log({ shot: a.shot }); }
  if (a.text || a.shot) log({ visible: await G.ev(TEXT), state: await state() });
}
await fs.writeFile(path.join(out, 'surf.jsonl'), rows.map(r => JSON.stringify(r)).join('\n'));
c.close(); process.exit(0);

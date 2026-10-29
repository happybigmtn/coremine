// Shared attach to the reference game: the loader tab (page) and the game OOPIF,
// with the execution context of the nested same-origin frame that holds the canvas.
import { connect, sleep, evalIn, click } from './cdp.mjs';
export async function attachGame() {
  const c = await connect();
  const { targetInfos } = await c.send('Target.getTargets');
  const pageT = targetInfos.find(t => t.type === 'page' && /\/mobile-game\//.test(t.url));
  const frameT = targetInfos.find(t => t.type === 'iframe' && /showcase\.evo-games\.com/.test(t.url));
  if (!pageT || !frameT) throw Error('game tab or frame missing');
  const s = (await c.send('Target.attachToTarget', { targetId: pageT.targetId, flatten: true })).sessionId;
  const g = (await c.send('Target.attachToTarget', { targetId: frameT.targetId, flatten: true })).sessionId;
  const ctxs = [];
  c.on(m => { if (m.method === 'Runtime.executionContextCreated' && m.sessionId === g && m.params.context.auxData?.type === 'default') ctxs.push(m.params.context); });
  await c.send('Runtime.enable', {}, g); await sleep(500);
  let gameCtx = null;
  for (const x of ctxs) {
    const r = await c.send('Runtime.evaluate', { expression: "document.querySelectorAll('canvas').length", contextId: x.id, returnByValue: true }, g).catch(() => null);
    if (r?.result?.value > 0) gameCtx = x.id;
  }
  const ev = async (expr, ms = 10000) => {
    const p = c.send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true, contextId: gameCtx }, g);
    const r = await Promise.race([p, new Promise((_, j) => setTimeout(() => j(new Error('timeout')), ms))]);
    if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 500));
    return r.result.value;
  };
  // offset of the canvas frame inside the page, for page-coordinate input and crops
  const offset = async () => {
    const outer = await evalIn(c, s, `(()=>{const r=document.querySelector('iframe').getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height}})()`);
    const inner = (await c.send('Runtime.evaluate', { expression: "(()=>{const f=[...document.querySelectorAll('iframe')].find(f=>{try{return f.contentDocument&&f.contentDocument.querySelector('canvas')}catch{return false}});if(!f)return {x:0,y:0};const r=f.getBoundingClientRect();return {x:r.x,y:r.y}})()", returnByValue: true }, g)).result.value;
    return { x: outer.x + inner.x, y: outer.y + inner.y, outer };
  };
  const gclick = async (x, y, hold) => { const o = await offset(); return click(c, s, o.x + x, o.y + y, hold); };
  const shot = async (clip) => (await c.send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale: 1 } } : {}) }, s)).data;
  return { c, s, g, ev, offset, gclick, shot, gameCtx, sleep };
}

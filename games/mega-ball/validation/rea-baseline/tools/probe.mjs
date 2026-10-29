// node probe.mjs OUT.json -- read-only: record the public product page's demo notice (jurisdiction refusal
// or not) and whether a game frame exists, with an epoch timestamp. Sends no input.
import fs from 'node:fs/promises';
import { connect, evaluate, epoch } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const page = targetInfos.find(t => t.type === 'page' && /evolution/.test(t.url));
const s = (await c.send('Target.attachToTarget', { targetId: page.targetId, flatten: true })).sessionId;
const r = await evaluate(c, s, `(()=>({url:location.origin+location.pathname,notice:[...document.querySelectorAll('*')].filter(e=>!e.children.length&&/demo|jurisdiction|not available/i.test(e.textContent)).map(e=>e.textContent.trim().slice(0,200)),iframes:[...document.querySelectorAll('iframe')].map(f=>{try{const u=new URL(f.src);return u.origin+u.pathname}catch{return null}}),buttons:[...document.querySelectorAll('button,a')].filter(b=>b.offsetParent&&/play|launch|demo/i.test(b.textContent)).map(b=>b.textContent.trim().slice(0,40))}))()`);
const out = { t: epoch(), iso: new Date().toISOString(), targets: targetInfos.map(t => ({ type: t.type, origin: (() => { try { const u = new URL(t.url); return u.origin + u.pathname; } catch { return t.url; } })() })), ...r };
await fs.writeFile(process.argv[2], JSON.stringify(out, null, 1)); console.log(JSON.stringify(out, null, 1)); c.close(); process.exit(0);

// node act.mjs OUT.png [click X Y | hover X Y | key K | wait MS]... -- companion input driver with an input log (stdout)
import fs from 'node:fs/promises'; import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const a = process.argv.slice(3); const out = process.argv[2];
for (let i = 0; i < a.length;) {
  const op = a[i++];
  if (op === 'click') { const x = +a[i++], y = +a[i++]; console.log(JSON.stringify({ t: epoch(), op, x, y })); await mouse(c, G.s, x, y); }
  else if (op === 'hover') { const x = +a[i++], y = +a[i++]; console.log(JSON.stringify({ t: epoch(), op, x, y })); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, G.s); }
  else if (op === 'key') { const k = a[i++]; console.log(JSON.stringify({ t: epoch(), op, k })); for (const type of ['keyDown', 'keyUp']) await c.send('Input.dispatchKeyEvent', { type, key: k, code: k === ' ' ? 'Space' : k.length === 1 ? 'Key' + k.toUpperCase() : k, text: type === 'keyDown' && k.length === 1 ? k : undefined, windowsVirtualKeyCode: k === ' ' ? 32 : k === 'Escape' ? 27 : k === 'Enter' ? 13 : k.toUpperCase().charCodeAt(0) }, G.s); }
  else if (op === 'wait') await sleep(+a[i++]);
  else if (op === 'shot') await screenshot(c, G.s, a[i++], fs);
}
if (out !== '-') await screenshot(c, G.s, out, fs);
c.close(); process.exit(0);

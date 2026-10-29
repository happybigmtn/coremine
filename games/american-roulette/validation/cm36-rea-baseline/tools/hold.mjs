// node hold.mjs X Y HOLD_MS -- press and hold at (X,Y) on the game page with the DOM observer running; prints wallet changes relative to the press
import fs from 'node:fs/promises';
import { connect, attachGame, sleep, epoch } from './cdp.mjs';
const [x, y, hold] = process.argv.slice(2).map(Number);
const c = await connect(); const G = await attachGame(c);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
await sleep(500); await G.ev('window.__cm36.drain()');
await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, G.s);
const t0 = epoch();
await c.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', buttons: 1, clickCount: 1 }, G.s);
await sleep(hold);
const t1 = epoch();
await c.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 }, G.s);
await sleep(1000);
const d = await G.ev('window.__cm36.drain()');
console.log(JSON.stringify({ press: t0, release_after_ms: Math.round(t1 - t0), changes: d.log.filter(l => ['total', 'balance', 'totalTitle'].includes(l[1])).map(l => [Math.round(l[0] - t0), l[1], l[2]]) }));
await G.ev('window.__cm36.stop()');
c.close(); process.exit(0);

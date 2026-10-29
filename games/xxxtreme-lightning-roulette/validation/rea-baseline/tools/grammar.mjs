// node grammar.mjs OUTDIR  -- interaction-grammar probe on the desktop betting view (1440x900).
// Attributable inputs (logged with epoch time and page coordinates), the read-only observer's DOM
// log (tooltips, wallet texts, roles) and a screenshot after each step. It never alters game state
// other than through the reference's own controls, and never replaces timers, RNG or responses.
import fs from 'node:fs/promises'; import path from 'node:path';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out] = process.argv.slice(2);
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const steps = []; let n = 0;
const roleXY = (role) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${role}"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0});if(!e)return null;const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`).then(p => p && [p[0] + G.off.x, p[1] + G.off.y]);
const snap = async (label) => {
  const st = await G.ev('window.__cm36.state()');
  const vis = await G.ev(`[...document.querySelectorAll('[data-role]')].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&/tooltip|toast|notification|message|error|limit|popup|dialog/i.test(e.dataset.role)}).map(e=>[e.dataset.role,(e.innerText||'').replace(/\\s+/g,' ').slice(0,120)])`);
  const file = `${String(++n).padStart(2, '0')}-${label}.png`; await screenshot(c, G.s, path.join(out, file), fs);
  steps.push({ t: epoch(), label, file, balance: st.balance, total: st.total, totalTitle: st.totalTitle, tooltip: st.tooltip, visible: vis });
  console.log(label, st.total, st.tooltip, JSON.stringify(vis).slice(0, 200));
};
const inputs = [];
const move = async (label, x, y) => { inputs.push({ t: epoch(), label, kind: 'move', x, y }); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, G.s); };
const click = async (label, x, y, hold = 0) => { inputs.push({ t: epoch(), label, kind: 'click', x, y, hold }); await mouse(c, G.s, x, y, { hold }); };
const key = async (label, k, code, vk, mods = 0) => { inputs.push({ t: epoch(), label, kind: 'key', key: k, mods }); await c.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: k, code, windowsVirtualKeyCode: vk, modifiers: mods }, G.s); if (k.length === 1 && !mods) await c.send('Input.dispatchKeyEvent', { type: 'char', key: k, code, text: k, modifiers: mods }, G.s); await sleep(60); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk, modifiers: mods }, G.s); };
// coordinates from raw/stills-desktop/betting-1440.png (same layout as CM-36's desktop table)
const P = { chip010: [537, 760], chip050: [603, 760], chip1: [668, 760], chip100: [866, 760], n17: [707, 441], red: [670, 670], split1720: [741, 441], corner: [741, 404], undo: [362, 763], dbl: [1080, 763], spin: [1240, 760], idle: [700, 120], dozen1: [455, 596] };
await move('wake', ...P.idle); await sleep(1500);
// start from an empty book: wait for bets open, then hold UNDO (clears every bet)
for (let i = 0; i < 400 && (await G.ev('window.__cm36.state()')).win; i++) await sleep(100);
await sleep(1500); await click('undo-hold-start', ...P.undo, 1600); await sleep(800); await snap('start');
for (const [k, xy] of [['hover-chip-0.10', P.chip010], ['hover-17', P.n17], ['hover-split', P.split1720], ['hover-undo', P.undo], ['hover-double', P.dbl], ['hover-spin', P.spin], ['hover-racetrack', [650, 257]]]) { await move(k, ...xy); await sleep(1300); await snap(k); }
await click('spin-empty-book', ...P.spin); await sleep(900); await snap('spin-empty-book');
await click('chip-0.10', ...P.chip010); await sleep(500);
await click('bet-17', ...P.n17); await sleep(700); await snap('bet-17');
await move('hover-placed-17', ...P.n17); await sleep(1300); await snap('hover-placed-17');
await click('bet-split-17-20', ...P.split1720); await sleep(700); await snap('bet-split');
await click('bet-dozen1', ...P.dozen1); await sleep(700); await snap('bet-dozen1');
await click('double', ...P.dbl); await sleep(900); await snap('double');
await click('undo', ...P.undo); await sleep(900); await snap('undo-1');
await click('undo', ...P.undo); await sleep(900); await snap('undo-2');
await key('ctrl-z', 'z', 'KeyZ', 90, 2); await sleep(900); await snap('ctrl-z');
await click('undo-hold-1500', ...P.undo, 1500); await sleep(900); await snap('undo-hold');
// limit refusal: straight-up max is 100 on this table; 100 chip twice on 17
await click('chip-100', ...P.chip100); await sleep(500);
await click('bet-17-100', ...P.n17); await sleep(700); await snap('bet-17-100');
await click('bet-17-100-again', ...P.n17); await sleep(250); await snap('over-limit-250ms'); await sleep(1200); await snap('over-limit-1450ms');
await click('double-over-limit', ...P.dbl); await sleep(300); await snap('double-over-limit');
await click('undo-hold-clear', ...P.undo, 1500); await sleep(900); await snap('cleared');
await click('chip-0.10', ...P.chip010); await sleep(400);
await click('bet-red', ...P.red); await sleep(600);
await key('space', ' ', 'Space', 32); await sleep(600); await snap('space-pressed');
await sleep(25000); await snap('after-round');
await key('space-rebet', ' ', 'Space', 32); await sleep(700); await snap('space-after-round');
await sleep(800); await snap('space-after-round-2');
const d = await G.ev('window.__cm36.drain()', 20000);
await fs.writeFile(path.join(out, 'grammar.json'), JSON.stringify({ inputs, steps, obsLog: d.log }, null, 0));
console.log('done', steps.length); c.close(); process.exit(0);

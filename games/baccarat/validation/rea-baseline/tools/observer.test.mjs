// node --test observer.test.mjs -- the observer must see a result element appear and leave within one frame,
// even between the old twelve-frame discovery ticks (Codex reviews of cbe88eec and be31aa13).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const SRC = readFileSync(new URL('./observer.js', import.meta.url), 'utf8');

function run(frameMs, from, to, frames) {
  let now = 0; let cb = null;
  const banner = { nodeType: 1, dataset: { role: 'game-result-winner' }, parentElement: null, innerText: 'PLAYER WINS',
    isConnected: false, getBoundingClientRect: () => ({ left: 10, top: 10, width: 100, height: 20, right: 110, bottom: 30 }) };
  const document = { querySelectorAll: (sel) => (sel === '[data-role]' && banner.isConnected ? [banner] : sel.includes('game-result-winner') && banner.isConnected ? [banner] : []) };
  const ctx = { document, innerWidth: 1440, innerHeight: 900, performance: { timeOrigin: 0, now: () => now },
    getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }),
    requestAnimationFrame: (f) => { cb = f; return 1; }, cancelAnimationFrame: () => {} };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(SRC, ctx);
  for (let i = 1; i <= frames; i++) {
    now = i * frameMs;
    banner.isConnected = now >= from && now < to;
    const f = cb; cb = null; f();
  }
  return ctx.window.__bac.log.filter(([, k]) => k === 'w:game-result-winner');
}

test('a banner shown between discovery ticks is logged on the frame it appears and the frame it leaves', () => {
  const log = run(50, 100, 700, 40);
  assert.equal(log[0][0], 100);
  assert.notEqual(log[0][2], null);
  const gone = log.find(([, , v]) => v === null);
  assert.equal(gone[0], 700);
});

test('at 60 fps a banner mounted at 16.7 ms and removed at 216.7 ms is logged within one frame', () => {
  const log = run(1000 / 60, 16, 216, 30);
  assert.ok(log[0][0] <= 16.7 + 1000 / 60, String(log[0][0]));
  const gone = log.find(([, , v]) => v === null);
  assert.ok(gone[0] <= 216.7 + 1000 / 60, String(gone[0]));
});

// node --test tools/test/  -- the real capture child (lookdev/still.mjs) links: its module graph loads,
// so against an unreachable CDP endpoint it fails on the connection, never on a missing import.
import test from 'node:test'; import assert from 'node:assert/strict';
import { execFile } from 'node:child_process'; import net from 'node:net';
const still = new URL('../lookdev/still.mjs', import.meta.url).pathname;
const freePort = () => new Promise(r => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });

test('lookdev/still.mjs loads and fails only on the unreachable CDP connection', async () => {
  const port = await freePort();
  const r = await new Promise(res => execFile(process.execPath, [still, 'out', 'x-link'], { env: { ...process.env, XLR_CDP: `http://127.0.0.1:${port}` }, timeout: 20000 }, (e, so, se) => res({ e, so, se })));
  assert.ok(r.e, 'the child must fail without a browser');
  assert.doesNotMatch(r.se, /SyntaxError/, `module graph failed to link:\n${r.se}`);
  assert.match(r.se, /fetch failed|ECONNREFUSED/, `expected a connection error, got:\n${r.se}`);
  assert.doesNotMatch(r.so, /SHOT_EPOCH/);
});

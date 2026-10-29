// node --test tools/test/  -- the recorded still time is when the frame was captured, not when the child started.
import test from 'node:test'; import assert from 'node:assert/strict';
import { runStill } from '../still-time.mjs';
import { epoch } from '../cdp.mjs';
const child = new URL('./delayed-still.mjs', import.meta.url).pathname;

test('a delayed capture child reports its own shot time', async () => {
  const t0 = epoch();
  const r = await runStill(child, ['out', 'x-gather'], { DELAY_MS: '700' }, t0);
  assert.equal(r.error, null);
  assert.ok(r.ms >= 700, `offset ${r.ms} ms should include the child's 700 ms delay`);
  assert.ok(r.requested_ms < 100, `requested ${r.requested_ms} ms should be the launch time`);
});

test('a child that reports no shot time records null, never the launch time', async () => {
  const t0 = epoch();
  const r = await runStill(child, ['out', 'x-strike'], { DELAY_MS: '0', NO_STAMP: '1' }, t0);
  assert.equal(r.ms, null);
});

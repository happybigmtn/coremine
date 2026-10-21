// The worker sleeps pollIntervalMs after a round in which every open journey only waited on
// the chain; a round that sent or finished something runs the next one at once.
import test from "node:test";
import assert from "node:assert/strict";
import { waitsOnChain } from "../client/worker.js";

test("a journey waiting for its commit deadline is a waiting round, not a busy one", () => {
  // The commitment landed; nothing can happen until the work window closes (900 s on devnet).
  assert.equal(waitsOnChain("committed"), true);
  for (const state of ["pending", "waiting-start", "waiting-starting-block", "waiting-starting-hash",
    "waiting-boundary", "waiting-finality"]) assert.equal(waitsOnChain(state), true, state);
  // A sent transaction, a finished journey or a pause is progress.
  for (const state of ["submitted", "closed", "expired", "paused"]) assert.equal(waitsOnChain(state), false, state);
});

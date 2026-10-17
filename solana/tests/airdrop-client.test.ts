import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm, readFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { CheckpointFile, CheckpointStore } from "../client/checkpoint.js";
import { decodeAirdropCheckpointV3, type AirdropCheckpointV3 } from "../client/airdrop-client.js";

test("airdrop checkpoints refuse mining formats, changed bindings and malformed pending/fences", () => {
  const state: AirdropCheckpointV3 = { kind: "airdrop-v3", version: 1, binding: "exact", completedActions: [] };
  assert.deepEqual(decodeAirdropCheckpointV3(JSON.stringify(state), "exact"), state);
  assert.throws(() => decodeAirdropCheckpointV3(JSON.stringify({ ...state, kind: undefined }), "exact"), /Not an airdrop/);
  assert.throws(() => decodeAirdropCheckpointV3(JSON.stringify(state), "other"), /binding differs/);
  for (const pending of [{}, { action: "append", signature: "a", wireBase64: "b", lastValidBlockHeight: "-1" }])
    assert.throws(() => decodeAirdropCheckpointV3(JSON.stringify({ ...state, pending }), "exact"), /pending/);
  assert.throws(() => decodeAirdropCheckpointV3(JSON.stringify({ ...state, minimumContextSlot: "18446744073709551616" }), "exact"), /read fence/);
});

test("typed airdrop and original mining files preserve independent formats and the shared local lease", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-airdrop-checkpoint-"));
  try {
    const mining = new CheckpointStore(directory);
    await mining.save({ version: 1, binding: "mine", completedActions: ["commit"] });
    const airdrop = new CheckpointFile<AirdropCheckpointV3>(directory, {
      filename: "airdrop-v3.json", decode: decodeAirdropCheckpointV3,
      initial: (binding) => ({ kind: "airdrop-v3", version: 1, binding, completedActions: [] }),
    });
    const release = await airdrop.lock();
    try {
      await assert.rejects(mining.lock(), /live worker/);
      const state = await airdrop.load("air");
      state.minimumContextSlot = "100";
      await airdrop.save(state);
      assert.deepEqual(await mining.load("mine"), { version: 1, binding: "mine", completedActions: ["commit"] });
      assert.equal((await airdrop.load("air")).minimumContextSlot, "100");
      assert.equal(JSON.parse(await readFile(join(directory, "airdrop-v3.json"), "utf8")).kind, "airdrop-v3");
    } finally { await release(); }
    const releaseMining = await mining.lock();
    await releaseMining();
  } finally { await rm(directory, { recursive: true, force: true }); }
});

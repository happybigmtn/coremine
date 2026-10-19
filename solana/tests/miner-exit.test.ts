import { test } from "node:test";
import assert from "node:assert/strict";
import { chmod, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { address } from "@solana/kit";
import { CheckpointStore } from "../client/checkpoint.js";
import { NativeMiner } from "../client/miner.js";

const statement = {
  genesis: new Uint8Array(32).fill(7),
  program: address("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES"),
  currency: address("11111111111111111111111111111112"),
  recipient: address("11111111111111111111111111111113"),
  modulus: new Uint8Array(256).fill(1),
  squarings: 1n,
  epoch: 1n,
  seed: new Uint8Array(32).fill(9),
};

async function runFake(script: string) {
  const directory = await mkdtemp(join(tmpdir(), "coremine-miner-exit-"));
  const executable = join(directory, "fake-miner");
  await writeFile(executable, `#!/bin/sh\n${script}\n`);
  await chmod(executable, 0o700);
  const lease = await new CheckpointStore(directory).lock();
  try {
    return await new NativeMiner(
      executable,
      join(directory, "values"),
      lease,
    ).run(statement);
  } finally {
    await lease();
    await rm(directory, { recursive: true, force: true });
  }
}

test("a miner that crashes mid-line reports its exit cause, not a parse error", async () => {
  await assert.rejects(
    runFake(`printf '{"step":"proof","partial'\necho "out of memory" >&2\nexit 137`),
    (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.doesNotMatch(error.message, /JSON/);
      assert.match(error.message, /exit code 137/);
      assert.match(error.message, /out of memory/);
      return true;
    },
  );
});

test("a miner killed by a signal reports the signal", async () => {
  await assert.rejects(runFake(`printf 'garbage'\nkill -9 $$`), (error: unknown) => {
    assert.ok(error instanceof Error);
    assert.doesNotMatch(error.message, /JSON/);
    assert.match(error.message, /SIGKILL/);
    return true;
  });
});

test("a refusing miner still reports its structured refusal code", async () => {
  await assert.rejects(
    runFake(`echo '{"step":"refused","code":"budget_exceeded"}'\nexit 2`),
    /Native miner refused or failed: budget_exceeded/,
  );
});

test("a successful miner's records are returned by step", async () => {
  const records = await runFake(
    `echo '{"step":"proof","value":"0x01"}'\necho '{"step":"done"}'`,
  );
  assert.deepEqual(records.get("proof"), { step: "proof", value: "0x01" });
  assert.ok(records.has("done"));
});

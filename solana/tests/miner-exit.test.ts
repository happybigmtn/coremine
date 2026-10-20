import { test } from "node:test";
import assert from "node:assert/strict";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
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

// The timeout only guards against a hang; the test waits on events, not on it.
test("an aborted miner run ends its whole process group and releases the journey lease", { timeout: 120_000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-miner-abort-"));
  const executable = join(directory, "fake-miner");
  // A wrapper whose own child inherits the lease: stopping only the wrapper would orphan it.
  await writeFile(executable, `#!/bin/sh\necho $$ > "${directory}/wrapper.pid"\nsleep 60 &\necho $! > "${directory}/child.pid"\nwait\n`);
  await chmod(executable, 0o700);
  const store = new CheckpointStore(directory);
  const lease = await store.lock();
  const controller = new AbortController();
  try {
    const running = new NativeMiner(executable, join(directory, "values"), lease, controller.signal).run(statement);
    // The wrapper writes its pids once its shell has started, which under load can take long:
    // wait for that event (or for the run to end without it), not for a guessed deadline.
    let ended = false;
    running.then(() => { ended = true; }, () => { ended = true; });
    const pid = async (name: string) => {
      for (;;) {
        const text = await readFile(join(directory, name), "utf8").catch(() => "");
        if (text.trim()) return Number(text.trim());
        if (ended) throw new Error(`the miner ended before writing ${name}`);
        await new Promise((resolve) => setTimeout(resolve, 10));
      }
    };
    const pids = [await pid("wrapper.pid"), await pid("child.pid")];
    controller.abort();
    await assert.rejects(running, /aborted|stopped/i);
    // The wrapper's orphaned child is reaped by init, not by this process, so for a while after
    // it exited it may remain a zombie: exited, its descriptors (the lease) closed. An exited
    // process is one that is absent or a zombie; kill(pid, 0) still finds a zombie.
    for (const item of pids) {
      const stat = await readFile(`/proc/${item}/stat`, "utf8").catch(() => undefined);
      assert.ok(stat === undefined || stat.slice(stat.lastIndexOf(")") + 2).startsWith("Z"), `process ${item} has exited`);
    }
    await lease();
    const again = await store.lock();
    await again();
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test("a miner run with an already aborted signal never starts", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-miner-abort-"));
  const executable = join(directory, "fake-miner");
  await writeFile(executable, `#!/bin/sh\ntouch "${directory}/started"\n`);
  await chmod(executable, 0o700);
  const lease = await new CheckpointStore(directory).lock();
  try {
    await assert.rejects(new NativeMiner(executable, join(directory, "values"), lease, AbortSignal.abort()).run(statement),
      /aborted|stopped/i);
    await assert.rejects(readFile(join(directory, "started")), { code: "ENOENT" });
  } finally {
    await lease();
    await rm(directory, { recursive: true, force: true });
  }
});

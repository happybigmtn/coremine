import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawn } from "node:child_process";

test("C child retains the actual journey lease after parent SIGKILL", async () => {
  const root = process.env.COREMINE_TEST_CLIENT_ROOT ?? resolve("client");
  const { CheckpointStore } = (await import(
    pathToFileURL(join(root, "checkpoint.ts")).href
  )) as typeof import("../client/checkpoint.js");
  const directory = await mkdtemp(join(tmpdir(), "coremine-c-child-lock-"));
  const parent = spawn(
    process.execPath,
    ["--import", "tsx", "tests/miner_parent.ts", directory],
    { stdio: ["ignore", "pipe", "inherit"] },
  );
  let workerPids: Array<number> = [];
  try {
    const died = new Promise<number | null>((resolve) =>
      parent.once("close", resolve),
    );
    await new Promise<void>((resolve, reject) => {
      parent.stdout.once("data", (chunk) =>
        String(chunk) === "computing\n"
          ? resolve()
          : reject(new Error("Invalid worker acknowledgement")),
      );
      parent.once("error", reject);
      parent.once("exit", () =>
        reject(new Error("Parent exited before computation began")),
      );
    });
    const pid = parent.pid;
    assert.ok(pid);
    workerPids = (await readFile(`/proc/${pid}/task/${pid}/children`, "utf8"))
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map(Number);
    assert.ok(
      workerPids.length > 0,
      "actual native C computation child must exist",
    );
    parent.kill("SIGKILL");
    await died;
    const store = new CheckpointStore(directory);
    let wronglyEntered = false;
    try {
      const unlock = await store.lock();
      wronglyEntered = true;
      await unlock();
    } catch (error) {
      assert.match(String(error), /live worker|flock failed/);
    }
    assert.equal(
      wronglyEntered,
      false,
      "restart must not enter while orphaned C writes checkpoints",
    );
    let unlock: (() => Promise<void>) | undefined;
    for (let attempt = 0; attempt < 800 && !unlock; attempt++) {
      try {
        unlock = await store.lock();
      } catch (error) {
        assert.match(String(error), /live worker|flock failed/);
        await new Promise((resolve) => setTimeout(resolve, 25));
      }
    }
    assert.ok(
      unlock,
      "original C child must finish and release its inherited descriptor",
    );
    await unlock();
  } finally {
    parent.kill("SIGKILL");
    for (const pid of workerPids) {
      try {
        process.kill(pid, "SIGTERM");
      } catch (error) {
        if (
          !(error instanceof Error) ||
          !("code" in error) ||
          error.code !== "ESRCH"
        )
          throw error;
      }
    }
    await rm(directory, { recursive: true, force: true });
  }
});

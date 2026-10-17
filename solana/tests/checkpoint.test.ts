import { test } from "node:test";
import assert from "node:assert/strict";
import {
  mkdtemp,
  rm,
  lstat,
  symlink,
  readFile,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CheckpointStore, decodeCheckpoint } from "../client/checkpoint.js";

test("checkpoint survives reload with private modes and rejects another binding", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-client-store-"));
  try {
    const store = new CheckpointStore(directory);
    await store.save({
      version: 1,
      binding: "one",
      completedActions: ["commit"],
      pending: {
        action: "advance:0",
        signature: "test-public-signature",
        wireBase64: "test-public-wire",
        lastValidBlockHeight: "123",
      },
    });
    assert.deepEqual((await store.load("one")).completedActions, ["commit"]);
    await assert.rejects(store.load("another"), /binding/);
    assert.equal(
      (await lstat(join(directory, "journey.json"))).mode & 0o777,
      0o600,
    );
    assert.equal((await lstat(directory)).mode & 0o777, 0o700);
    assert.throws(
      () =>
        decodeCheckpoint(
          '{"version":1,"binding":"one","completedActions":[],"hint":1.5}',
          "one",
        ),
      /hint/,
    );
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test("checkpoint refuses a symlink without reading or altering its target", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-client-link-"));
  try {
    const victim = join(directory, "victim");
    await writeFile(victim, "unchanged", { mode: 0o600 });
    await symlink(victim, join(directory, "journey.json"));
    await assert.rejects(new CheckpointStore(directory).load("one"), /Unsafe/);
    assert.equal(await readFile(victim, "utf8"), "unchanged");
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test("durable read fence accepts canonical u64 slots and rejects lossy values", () => {
  for (const slot of ["0", "18446744073709551615"]) {
    assert.equal(
      decodeCheckpoint(
        JSON.stringify({
          version: 1,
          binding: "fence",
          completedActions: [],
          minimumContextSlot: slot,
        }),
        "fence",
      ).minimumContextSlot,
      slot,
    );
  }
  for (const slot of [1, 1.5, true, "01", "-1", "18446744073709551616"]) {
    assert.throws(
      () =>
        decodeCheckpoint(
          JSON.stringify({
            version: 1,
            binding: "fence",
            completedActions: [],
            minimumContextSlot: slot,
          }),
          "fence",
        ),
      /read fence/,
    );
  }
});

test("kernel lock excludes another worker and permits a subsequent acquisition", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-client-lock-"));
  try {
    const store = new CheckpointStore(directory);
    const release = await store.lock();
    try {
      await assert.rejects(
        new CheckpointStore(directory).lock(),
        /live worker|flock failed/,
      );
    } finally {
      await release();
    }
    const second = await new CheckpointStore(directory).lock();
    await second();
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test("independent journeys do not contend on one process-global lock", async () => {
  const directory = await mkdtemp(
    join(tmpdir(), "coremine-client-independent-"),
  );
  try {
    const releaseA = await new CheckpointStore(join(directory, "a")).lock();
    try {
      const releaseB = await new CheckpointStore(join(directory, "b")).lock();
      await releaseB();
    } finally {
      await releaseA();
    }
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test("patched transitive TOML parser retains the pinned Anchor configuration API", async () => {
  const toml = await import("toml");
  const parsed = toml.parse(
    await readFile(new URL("../Anchor.toml", import.meta.url), "utf8"),
  );
  assert.deepEqual(
    { ...parsed.toolchain },
    {
      anchor_version: "2.0.0-rc.2",
      package_manager: "npm",
    },
  );
});

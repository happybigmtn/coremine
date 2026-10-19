import { test } from "node:test";
import assert from "node:assert/strict";
import {
  mkdtemp,
  rm,
  lstat,
  symlink,
  readFile,
  writeFile,
  chmod,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  CheckpointStore,
  controlNativeJourneyV1,
  decodeCheckpoint,
  JourneyLockedError,
} from "../client/checkpoint.js";
import { createNoopSigner, createSolanaRpcFromTransport } from "@solana/kit";
import {
  NativeMiningClient,
  PROGRAM,
  type NativeClientOptions,
} from "../client/native-client.js";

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
      // A held lease is its own error type, so a caller can wait for it (an orphaned
      // miner holds its journey until it exits) instead of counting it as a failure.
      await assert.rejects(
        new CheckpointStore(directory).lock(),
        (error: unknown) => error instanceof JourneyLockedError && /live worker/.test(error.message),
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

// Proposed journey-control API controls: UNRUN at source authoring. These use
// local journals, not program state, signatures, transports or chain admission.
test("pause marker is optional for old checkpoints and refuses nonbooleans", () => {
  const old = { version: 1, binding: "old", completedActions: [] };
  assert.equal(decodeCheckpoint(JSON.stringify(old), "old").paused, undefined);
  for (const paused of [false, true])
    assert.equal(decodeCheckpoint(JSON.stringify({ ...old, paused }), "old").paused, paused);
  for (const paused of [null, 0, 1, "true", [], {}])
    assert.throws(() => decodeCheckpoint(JSON.stringify({ ...old, paused }), "old"), /paused marker/);
});

test("local status is redacted and pause/resume retain exact recovery data in every mining format", async () => {
  const binding = "a".repeat(64);
  const formats = [
    ["direct", "journey.json", undefined],
    ["paid-tip", "paid-tip-v1.json", "native-paid-tip-v1"],
    ["pda-paid-tip", "pda-paid-tip-v1.json", "native-pda-paid-tip-v1"],
    ["aggregate", "aggregate-v1.json", "native-aggregate-v1"],
  ] as const;
  for (const [kind, filename, marker] of formats) {
    const directory = await mkdtemp(join(tmpdir(), "coremine-control-format-"));
    try {
      const original = {
        version: 1, binding, ...(marker ? { kind: marker } : {}),
        completedActions: ["private-action"], minimumContextSlot: "81",
        pending: { action: "private-action", signature: "private-signature",
          wireBase64: "private-wire", lastValidBlockHeight: "123" },
        failure: "private-failure", commitment: "private-commitment",
        proofData: "private-proof", transcript: "private-transcript",
        recipientConsent: "private-consent", pdaReceipt: "private-receipt",
        preservedExtension: { root: "private-root", position: "7" },
        collected: true,
      };
      const path = join(directory, filename);
      const bytes = JSON.stringify(original);
      await writeFile(path, bytes, { mode: 0o600 });
      const options = { directory, binding, kind };
      const status = await controlNativeJourneyV1({ ...options, action: "status" });
      assert.deepEqual(status, {
        version: 1, kind, evidence: "local-checkpoint-only", paused: false,
        hasPendingTransaction: true, pendingMayStillLand: true,
        hasRetainedFailure: true, locallyCollected: true,
        completedActionCount: 1, minimumContextSlot: "81", ready_to_mine: false,
      });
      assert.equal(JSON.stringify(status).includes("private-"), false);
      assert.equal(await readFile(path, "utf8"), bytes);
      assert.equal((await controlNativeJourneyV1({ ...options, action: "pause" })).paused, true);
      assert.deepEqual(JSON.parse(await readFile(path, "utf8")), { ...original, paused: true });
      // A separate operation reloads from disk rather than an in-memory flag.
      assert.equal((await controlNativeJourneyV1({ ...options, action: "status" })).paused, true);
      assert.equal((await controlNativeJourneyV1({ ...options, action: "resume" })).paused, false);
      assert.equal(await readFile(path, "utf8"), bytes);
      assert.equal((await lstat(path)).mode & 0o777, 0o600);
    } finally { await rm(directory, { recursive: true, force: true }); }
  }
});

test("control refuses missing, wrong-domain, wrong-kind and unsafe existing journals without rewriting them", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-control-refusal-"));
  const binding = "b".repeat(64);
  const options = { directory, binding, kind: "direct", action: "pause" } as const;
  try {
    await assert.rejects(controlNativeJourneyV1(options), { code: "ENOENT" });
    await assert.rejects(lstat(join(directory, "journey.json")), { code: "ENOENT" });
    const path = join(directory, "journey.json");
    const original = JSON.stringify({ version: 1, binding, completedActions: [] });
    await writeFile(path, original, { mode: 0o600 });
    await assert.rejects(controlNativeJourneyV1({ ...options, binding: "c".repeat(64) }), /binding/);
    await writeFile(path, JSON.stringify({ version: 1, binding, completedActions: [], kind: "native-paid-tip-v1" }));
    await assert.rejects(controlNativeJourneyV1(options), /kind differs/);
    await writeFile(path, original);
    await chmod(path, 0o644);
    await assert.rejects(controlNativeJourneyV1(options), /Unsafe/);
    await chmod(path, 0o600);
    await chmod(directory, 0o755);
    await assert.rejects(controlNativeJourneyV1(options), /Unsafe/);
    await chmod(directory, 0o700);
    await rm(path);
    const victim = join(directory, "victim");
    await writeFile(victim, original, { mode: 0o600 });
    await symlink(victim, path);
    await assert.rejects(controlNativeJourneyV1(options), /Unsafe/);
    assert.equal(await readFile(victim, "utf8"), original);
    await rm(path);
    await writeFile(path, original, { mode: 0o600 });
    const link = join(directory, "directory-link");
    await symlink(directory, link);
    await assert.rejects(controlNativeJourneyV1({ ...options, directory: link }), /Unsafe/);
    assert.equal(await readFile(path, "utf8"), original);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("control shares the existing worker lease and refuses a busy journey without clearing pending bytes", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-control-busy-"));
  const binding = "d".repeat(64);
  const store = new CheckpointStore(directory);
  try {
    await store.save({ version: 1, binding, completedActions: [], pending: {
      action: "commit", signature: "retained", wireBase64: "retained-wire", lastValidBlockHeight: "123",
    } });
    const before = await readFile(join(directory, "journey.json"), "utf8");
    const release = await store.lock();
    try {
      await assert.rejects(controlNativeJourneyV1({ directory, binding, kind: "direct", action: "pause" }), /live worker|flock failed/);
      assert.equal(await readFile(join(directory, "journey.json"), "utf8"), before);
    } finally { await release(); }
    const paused = await controlNativeJourneyV1({ directory, binding, kind: "direct", action: "pause" });
    assert.equal(paused.pendingMayStillLand, true);
    assert.equal((await store.load(binding)).pending?.wireBase64, "retained-wire");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("paused tick refuses local work and RPC before pending reconciliation, while retaining failures", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-control-tick-"));
  let requests = 0, transactionSigns = 0;
  const rpc = createSolanaRpcFromTransport(async () => { requests += 1; throw new Error("unexpected RPC"); });
  const options: NativeClientOptions = {
    rpc, boundaryRpcs: [{ identity: "first", rpc }, { identity: "second", rpc }],
    signer: { ...createNoopSigner(PROGRAM), signTransactions: async () => {
      transactionSigns += 1; throw new Error("unexpected transaction signing");
    } },
    currency: PROGRAM, epoch: PROGRAM, recipient: PROGRAM, directory,
    minerExecutable: join(directory, "miner-must-not-run"), maximumPriorityMicroLamports: 0n,
  };
  const binding = "e".repeat(64);
  const state = { version: 1, binding, completedActions: [], paused: true,
    pending: { action: "commit", signature: "retained", wireBase64: "retained-wire", lastValidBlockHeight: "123" } } as const;
  try {
    // Isolate the existing public tick boundary. This deliberately does not
    // exercise open(), forge program accounts, or claim deployment admission.
    const client: NativeMiningClient = Reflect.construct(NativeMiningClient, [options]);
    Reflect.set(client, "checkpoint", { binding });
    await writeFile(join(directory, "journey.json"), JSON.stringify(state), { mode: 0o600 });
    assert.equal(await client.tick(), "paused");
    assert.equal(requests, 0);
    assert.equal(transactionSigns, 0);
    await assert.rejects(lstat(join(directory, "values")), { code: "ENOENT" });
    await writeFile(join(directory, "journey.json"), JSON.stringify({ ...state, failure: "retained failure" }));
    await assert.rejects(client.tick(), /Retained transaction failure/);
    assert.equal(requests, 0);
    assert.equal(transactionSigns, 0);
    await writeFile(join(directory, "journey.json"), JSON.stringify(state));
    await controlNativeJourneyV1({ directory, binding, kind: "direct", action: "resume" });
    await assert.rejects(client.tick(), /unexpected RPC/);
    assert.equal(requests, 1);
    assert.equal(transactionSigns, 0);
    assert.deepEqual((await new CheckpointStore(directory).load(binding)).pending, state.pending);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

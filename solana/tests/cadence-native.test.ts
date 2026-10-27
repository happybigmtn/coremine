import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, lstat, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { address, generateKeyPairSigner } from "@solana/kit";
import { NativeAdmittedDeploymentV1, openNativeMiningV1, stepNativeEpochV1, PROGRAM } from "../client/native-client.js";
import { admissionFixture } from "./admission-fixture.js";

async function fixture() {
  const chain = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  chain.serveChain();
  const directory = await mkdtemp(join(tmpdir(), "coremine-cadence-native-"));
  let signing = 0;
  const generated = await generateKeyPairSigner();
  const signer = { ...generated, signTransactions: async () => { signing++; throw new Error("cadence test attempted signing"); } };
  const options = { rpc: chain.rpc, boundaryRpcs: chain.options.boundaryRpcs,
    deployment: NativeAdmittedDeploymentV1.create(chain.options), signer,
    recipient: signer.address, currency: chain.currency, expectedGenesis: PROGRAM, directory,
    minerExecutable: "/never-invoked", maximumPriorityMicroLamports: 0n,
    miningBudget: { maximumFeeLamports: 100_000n, maximumRentLamports: 100_000_000n, reserveLamports: 1n } };
  return { chain, directory, options, signing: () => signing, dispose: () => rm(directory, { recursive: true, force: true }) };
}

test("bootstrap refuses cadence before starting or seeding an epoch", async () => {
  const f = await fixture();
  try {
    const result = await stepNativeEpochV1({ ...f.options, admitEpoch: async () => false,
      maximumTransactionFeeLamports: 100_000n, maximumEpochRentLamports: 100_000_000n, balanceReserveLamports: 1n });
    assert.equal(result.state, "cadence-wait");
    assert.equal(f.signing(), 0);
    assert.ok(!f.chain.requests.includes("sendTransaction"));
    assert.ok(!f.chain.requests.includes("simulateTransaction"));
  } finally { await f.dispose(); }
});

test("epoch selection rechecks cadence after bootstrap and does no work when the setting races", async () => {
  const f = await fixture();
  let admissions = 0;
  try {
    const opened = await openNativeMiningV1({ ...f.options, admitEpoch: async () => ++admissions === 1 });
    assert.equal(opened.phase === "bootstrap" ? opened.bootstrap.state : opened.phase, "cadence-wait");
    assert.equal(admissions, 2); assert.equal(f.signing(), 0);
    assert.ok(!f.chain.requests.includes("sendTransaction"));
    await assert.rejects(lstat(join(f.directory, "mining")), { code: "ENOENT" });
    const selected = JSON.parse(await readFile(join(f.directory, "active-epoch-v1.json"), "utf8"));
    assert.equal(selected.selected, undefined);
  } finally { await f.dispose(); }
});

test("selection is durable and recorded before any mining client can open", async () => {
  const f = await fixture();
  let recorded = false;
  try {
    await assert.rejects(openNativeMiningV1({ ...f.options, admitEpoch: async () => true,
      onEpochSelected: async (start, epoch) => {
        const selected = JSON.parse(await readFile(join(f.directory, "active-epoch-v1.json"), "utf8"));
        assert.equal(selected.selected.epoch, epoch);
        assert.equal(selected.selected.startTime, String(start));
        recorded = true;
        throw new Error("stop at durable worker save");
      } }), /durable worker save/);
    assert.equal(recorded, true); assert.equal(f.signing(), 0);
    await assert.rejects(lstat(join(f.directory, "mining")), { code: "ENOENT" });
    assert.ok(!f.chain.requests.includes("sendTransaction"));
  } finally { await f.dispose(); }
});

test("an already selected journey reopens while new admissions are paused", async () => {
  const f = await fixture();
  let pausedAdmissions = 0;
  try {
    const opened = await openNativeMiningV1({ ...f.options, admitEpoch: async () => true });
    assert.equal(opened.phase, "mining");
    const resumed = await openNativeMiningV1({ ...f.options, admitEpoch: async () => { pausedAdmissions++; return false; } });
    assert.equal(resumed.phase, "mining");
    assert.equal(pausedAdmissions, 0);
    assert.equal(f.signing(), 0);
    assert.deepEqual(f.chain.sent, []);
  } finally { await f.dispose(); }
});

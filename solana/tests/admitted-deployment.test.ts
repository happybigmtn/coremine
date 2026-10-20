// The admitted deployment: one object per run owns the pins, the transports, the verified
// code, the re-admission cadence and the request count, and hands out fenced snapshots.
// These controls count the requests a mining tick sends over a fake chain; the counts at
// 84edb30 (before the session) are noted beside each bound.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { address, createSolanaRpcFromTransport, generateKeyPairSigner, getProgramDerivedAddress, isSolanaError,
  SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR, type RpcTransport } from "@solana/kit";
import { NativeAdmittedDeploymentV1 } from "../client/admitted-deployment.js";
import { NativeMiningClient, openNativeMiningV1, PROGRAM, TOKEN_GATE } from "../client/native-client.js";
import { retryingTransport } from "../client/rpc.js";
import { admissionFixture, addressBytes, type AdmissionFixture } from "./admission-fixture.js";

const CLASSIC = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const budget = { maximumFeeLamports: 100000n, maximumRentLamports: 100000000n, reserveLamports: 1n };
/** Program accounts the size of real programs, so a full code read is visible. */
async function chain() {
  const fixture = await admissionFixture(CLASSIC, true, 20_000);
  fixture.honourSlices(); fixture.serveChain();
  return fixture;
}
const session = (fixture: AdmissionFixture, readmitIntervalMs?: number) => NativeAdmittedDeploymentV1.create({
  rpc: fixture.rpc, boundaryRpcs: fixture.boundaryRpcs, currency: fixture.currency, deploymentAdmission: fixture.pins,
  ...(readmitIntervalMs === undefined ? {} : { readmitIntervalMs }) });
const count = (fixture: AdmissionFixture, mark: number, method?: string) =>
  fixture.since(mark).filter((item) => method === undefined || item === method).length;

test("an admission reads each distinct endpoint once, even when the primary is a boundary endpoint", async () => {
  const fixture = await chain();
  // The primary transport is boundary endpoint "a"; 84edb30 read it twice (3 snapshots).
  assert.equal(fixture.rpc, fixture.boundaryRpcs[0].rpc);
  const deployment = session(fixture);
  assert.equal((await deployment.admit(64n)).slot, 64n);
  assert.equal(count(fixture, 0, "getMultipleAccounts"), 2);
  assert.deepEqual(fixture.log.filter((item) => item.method === "getMultipleAccounts").map((item) => item.provider), ["a", "b"]);
  assert.equal(deployment.requests, fixture.log.length);
});

test("verified code is the session's own: a second admission slices it, a new session reads it in full", async () => {
  const fixture = await chain();
  const first = session(fixture);
  await first.admit(64n);
  const full = fixture.accountBytes();
  await first.admit(64n);
  const sliced = fixture.accountBytes() - full;
  assert.ok(sliced < full / 4, `the session's later admission reads metadata only: ${sliced} of ${full}`);
  await session(fixture).admit(64n);
  assert.ok(fixture.accountBytes() - full - sliced >= full, "another session verifies the code itself");
});

test("a fenced snapshot is one read of currency, epoch and Clock, refused below its fence", async () => {
  const fixture = await chain();
  const deployment = session(fixture);
  await deployment.admit(64n);
  const mark = fixture.log.length;
  const view = await deployment.snapshot(64n, { epoch: fixture.epoch, commitment: "confirmed" });
  assert.deepEqual(fixture.since(mark), ["getMultipleAccounts"]);
  assert.equal(view.slot, 64n);
  assert.equal(view.epoch?.number, 1n);
  assert.equal(view.clock?.unixTimestamp, 5n);
  await assert.rejects(deployment.snapshot(65n, { commitment: "confirmed" }), /fence/);
});

test("a request budget paces the session's requests over every endpoint", async () => {
  const fixture = await chain();
  const deployment = NativeAdmittedDeploymentV1.create({ rpc: fixture.rpc, boundaryRpcs: fixture.boundaryRpcs,
    currency: fixture.currency, deploymentAdmission: fixture.pins, requestBudget: { requests: 2, intervalMs: 150 } });
  const started = Date.now();
  // Four requests: two genesis and two account snapshots, at most two per 150 ms.
  await deployment.admit(64n);
  assert.equal(deployment.requests, 4);
  assert.ok(Date.now() - started >= 150, `paced: ${Date.now() - started} ms`);
});

/** A direct journey whose commitment is computed but not yet recorded. */
async function journey(fixture: AdmissionFixture, readmitIntervalMs?: number) {
  const signer = await generateKeyPairSigner();
  const directory = await mkdtemp(join(tmpdir(), "coremine-session-"));
  const client = await NativeMiningClient.open({ ...fixture.options, signer, recipient: TOKEN_GATE, directory,
    deployment: session(fixture, readmitIntervalMs), minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n,
    miningBudget: budget });
  const commitment = "11".repeat(32);
  const state = Reflect.get(client, "checkpoint") as { commitment?: string };
  state.commitment = commitment;
  await client.store.save(state as never);
  const [account] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [new TextEncoder().encode("native-commit"), addressBytes(fixture.epoch), Buffer.from(commitment, "hex")] });
  const record = async () => fixture.setAccount(account, PROGRAM, false, new Uint8Array(await fixture.program.coder.accounts.encode(
    "nativeCommitment", { currency: fixture.currency, epoch: fixture.epoch, value: Array.from(Buffer.from(commitment, "hex")),
      registered: 1n, expires: 25n, rentRecipient: signer.address, bump: 255, padding: new Array<number>(7).fill(0) })));
  return { client, directory, record };
}

test("a mining tick admits at most once, and a waiting tick reads one fenced snapshot", async () => {
  const fixture = await chain();
  const { client, directory, record } = await journey(fixture);
  try {
    // Records the commitment: one admission before signing (84edb30: 29 requests, two admissions).
    let mark = fixture.log.length;
    assert.equal(await client.tick(), "pending");
    assert.equal(count(fixture, mark, "getGenesisHash"), 2, fixture.since(mark).join());
    assert.ok(count(fixture, mark) <= 14, fixture.since(mark).join());
    assert.equal(fixture.sent.length, 1);
    // The transaction finalized: the pending tick reads the snapshot, its budget's rent quote
    // and the signature status (84edb30: 16 requests, two admissions).
    await record();
    const pending = (Reflect.get(client, "checkpoint") as { pending: { signature: string } }).pending;
    fixture.statuses.set(pending.signature, { slot: 64, confirmations: null, err: null, confirmationStatus: "finalized" });
    mark = fixture.log.length;
    assert.equal(await client.tick(), "submitted");
    assert.ok(count(fixture, mark) <= 3, fixture.since(mark).join());
    // Waiting for the commitment deadline (84edb30: 11 requests).
    mark = fixture.log.length;
    assert.equal(await client.tick(), "committed");
    assert.ok(count(fixture, mark) <= 2, fixture.since(mark).join());
    assert.equal(count(fixture, mark, "getGenesisHash"), 0);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("once the re-admission interval has passed, a waiting tick admits the deployment again", async () => {
  const fixture = await chain();
  const { client, directory, record } = await journey(fixture, 0);
  try {
    await record();
    const mark = fixture.log.length;
    assert.equal(await client.tick(), "committed");
    assert.equal(count(fixture, mark, "getGenesisHash"), 2);
    assert.equal(count(fixture, mark, "getMultipleAccounts"), 3);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("opening a journey selects and opens its epoch with one admitted session", async () => {
  const fixture = await chain();
  const signer = await generateKeyPairSigner();
  const directory = await mkdtemp(join(tmpdir(), "coremine-session-open-"));
  try {
    const { epoch: _, ...options } = fixture.options;
    const deployment = session(fixture);
    await deployment.admit();
    const base = { ...options, signer, recipient: TOKEN_GATE, directory, expectedGenesis: PROGRAM, deployment,
      minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n, miningBudget: budget };
    // 84edb30: 42 requests (six admissions) cold, 20 once selected.
    let mark = fixture.log.length;
    assert.equal((await openNativeMiningV1(base)).phase, "mining");
    assert.equal(count(fixture, mark, "getGenesisHash"), 0, fixture.since(mark).join());
    assert.ok(count(fixture, mark) <= 8, fixture.since(mark).join());
    mark = fixture.log.length;
    assert.equal((await openNativeMiningV1(base)).phase, "mining");
    assert.ok(count(fixture, mark) <= 4, fixture.since(mark).join());
  } finally { await rm(directory, { recursive: true, force: true }); }
});

/** A transport answering `busy` HTTP 429s before it answers. */
function busyTransport(busy: number) {
  let calls = 0;
  const inner: RpcTransport = async <T>({ payload }: Parameters<RpcTransport>[0]) => {
    calls += 1;
    if (calls <= busy) {
      const { SolanaError } = await import("@solana/kit");
      throw new SolanaError(SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR, { headers: new Headers(), message: "busy", statusCode: 429 });
    }
    return { jsonrpc: "2.0", id: (payload as { id: string }).id, result: 7 } as T;
  };
  return { inner, calls: () => calls };
}

test("busy answers are retried in the transport only, for as long as the worker's policy allows", async () => {
  const { inner, calls } = busyTransport(9);
  const rpc = createSolanaRpcFromTransport(retryingTransport(inner, { attempts: Infinity, firstDelayMs: 1, maximumDelayMs: 2 }));
  assert.equal(await rpc.getSlot().send(), 7n);
  assert.equal(calls(), 10);
  const bounded = busyTransport(9);
  const tool = createSolanaRpcFromTransport(retryingTransport(bounded.inner, { attempts: 3, firstDelayMs: 1, maximumDelayMs: 2 }));
  await assert.rejects(tool.getSlot().send(), (thrown) => isSolanaError(thrown, SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR));
  assert.equal(bounded.calls(), 3);
});

test("a stop aborts a transport waiting out a busy endpoint", async () => {
  const { inner } = busyTransport(1_000_000);
  const stop = new AbortController();
  const rpc = createSolanaRpcFromTransport(retryingTransport(inner, { attempts: Infinity, firstDelayMs: 50, maximumDelayMs: 50 },
    undefined, stop.signal));
  const started = Date.now();
  setTimeout(() => stop.abort(), 120);
  await assert.rejects(rpc.getSlot().send());
  assert.ok(Date.now() - started < 1000);
});

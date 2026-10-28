import test from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { address, getBase58Decoder } from "@solana/kit";
import { CadenceRecordReader, verifyCadenceRecord, type CadenceRecordContext } from "../client/cadence-record.js";
import { WorkerCadence, type CadenceWorkerState } from "../client/worker-cadence.js";
import { encodeCadenceState, initialCadenceState, parseCadence } from "../client/cadence.js";

function signerFixture() {
  const keys = generateKeyPairSync("ed25519");
  const recipient = address(getBase58Decoder().decode(keys.publicKey.export({ format: "der", type: "spki" }).subarray(-32)));
  const context: CadenceRecordContext = { api: { url: "https://schedule.example/v1/cadence", site: "native-worker" },
    recipient, genesis: "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG",
    program: address("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm"), currency: address("GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT") };
  const record = (revision = 1n, setting = "4") => {
    const message = ["Rsociety Core mining: set claim schedule (cadence-v1)", "",
      "Set how often this miner claims. This does not move any funds.", "", "Network: Solana devnet (chain=devnet)",
      `Genesis: ${context.genesis}`, `Mine program: ${context.program}`, `Currency: ${context.currency}`, "Site: native-worker",
      `API: ${context.api.url}`, `Recipient: ${recipient}`, `Signer: ${recipient}`, "Setting version: 1", `Claims per day: ${setting}`,
      "Phase seconds: auto", `Previous revision: ${revision - 1n}`, `Nonce: ${"ab".repeat(16)}`, "Issued at: 1000", "Valid until: 1300"].join("\n");
    return { recipient, genesis: context.genesis, cluster: "devnet", revision: String(revision),
      setting: { claimsPerDay: "every_epoch" }, // unsigned convenience fields never win
      signed: { message, signer: recipient, signature: getBase58Decoder().decode(sign(null, Buffer.from(message), keys.privateKey)) } };
  };
  return { context, record };
}

test("server cadence verifies exact signed bytes, domain and monotonic revision", async () => {
  const f = signerFixture();
  const verified = await verifyCadenceRecord(f.record(), f.context);
  assert.equal(verified.config.claimsPerDay, 4);
  await assert.rejects(verifyCadenceRecord({ ...f.record(), recipient: f.context.program }, f.context));
  await assert.rejects(verifyCadenceRecord(f.record(), { ...f.context, genesis: f.context.program }));
  const changed = f.record(); changed.signed.message = changed.signed.message.replace("Claims per day: 4", "Claims per day: 24");
  await assert.rejects(verifyCadenceRecord(changed, f.context));
  await assert.rejects(verifyCadenceRecord(f.record(1n, "24"), f.context, verified), /rollback|equivocation/);
  const next = await verifyCadenceRecord(f.record(2n, "24"), f.context, verified);
  await assert.rejects(verifyCadenceRecord(f.record(), f.context, next), /rollback/);
  assert.equal((await verifyCadenceRecord(f.record(), f.context, verified)).revision, 1n);
});

test("a fee payer cannot change the recipient's cadence without the recipient's signature", async () => {
  const f = signerFixture();
  const payer = generateKeyPairSync("ed25519");
  const payerAddress = address(getBase58Decoder().decode(payer.publicKey.export({ format: "der", type: "spki" }).subarray(-32)));
  const record = f.record();
  const message = record.signed.message.replace(`Signer: ${f.context.recipient}`, `Signer: ${payerAddress}`);
  record.signed = { message, signer: payerAddress,
    signature: getBase58Decoder().decode(sign(null, Buffer.from(message), payer.privateKey)) };
  await assert.rejects(verifyCadenceRecord(record, f.context));
});

test("a revoked helper voids its record instead of retaining a server cache", async () => {
  const f = signerFixture(), directory = await mkdtemp(join(tmpdir(), "cadence-revoked-"));
  const helper = generateKeyPairSync("ed25519");
  const helperAddress = address(getBase58Decoder().decode(helper.publicKey.export({ format: "der", type: "spki" }).subarray(-32)));
  const record = f.record();
  const message = record.signed.message.replace(`Signer: ${f.context.recipient}`, `Signer: ${helperAddress}`);
  record.signed = { message, signer: helperAddress,
    signature: getBase58Decoder().decode(sign(null, Buffer.from(message), helper.privateKey)) };
  let live = true, calls = 0;
  const context = { ...f.context, helperExists: async () => live };
  try {
    const reader = new CadenceRecordReader(context, directory, async () => {
      calls++;
      if (calls > 2) throw new Error("offline");
      return Response.json(record);
    }, () => {});
    assert.equal((await reader.read(0)).source, "server");
    live = false;
    assert.deepEqual(await reader.read(60_000), { config: parseCadence(), source: "none", revision: null });
    assert.equal((await reader.read(120_000)).source, "none");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("server outage re-verifies the cached record, logs once and retries after backoff", async () => {
  const f = signerFixture(), directory = await mkdtemp(join(tmpdir(), "cadence-record-"));
  const warnings: string[] = [];
  let calls = 0;
  const fetcher: typeof fetch = async (_url, request) => {
    assert.equal(request?.method, "GET"); calls++;
    if (calls === 1) return Response.json(f.record());
    throw new Error("offline");
  };
  try {
    const reader = new CadenceRecordReader(f.context, directory, fetcher, (reason) => warnings.push(reason));
    assert.equal((await reader.read(0)).source, "server");
    assert.equal((await reader.read(59_999)).source, "server"); assert.equal(calls, 1);
    const fallback = await reader.read(60_000);
    assert.equal(fallback.source, "server-cached"); assert.equal(fallback.config.claimsPerDay, 4);
    await reader.read(120_000); assert.equal(warnings.length, 1);
    const raw = JSON.parse(await readFile(join(directory, "cadence-record-v1.json"), "utf8"));
    assert.equal((await verifyCadenceRecord(raw, f.context)).config.claimsPerDay, 4);
    const restarted = new CadenceRecordReader(f.context, directory, fetcher, () => {});
    assert.equal((await restarted.read(180_000)).source, "server-cached");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("no verified schedule defaults to every_epoch and source appears in worker status", async () => {
  const f = signerFixture(), directory = await mkdtemp(join(tmpdir(), "cadence-default-"));
  try {
    const reader = new CadenceRecordReader(f.context, directory, async () => new Response("", { status: 404 }), () => {});
    const record = await reader.read(0);
    assert.deepEqual(record, { config: parseCadence(), source: "none", revision: null });
    const state: CadenceWorkerState = {};
    const worker = new WorkerCadence({ ...f.context, stateRoot: directory, state, selfPaying: true, save: async () => {},
      server: reader, candidate: async () => ({ now: 2000n, start: 2000n, proofDeadline: 4700n, helper: null }) });
    assert.equal(await worker.allows(), true); assert.equal(worker.status().cadenceSource, "none");
    state.cadence = encodeCadenceState(initialCadenceState("paused", 0n)); state.recordSequence = "5";
    assert.equal(await worker.allows(), false);
    assert.equal(worker.status().cadenceSource, "none");
  } finally { await rm(directory, { recursive: true, force: true }); }
});


test("signed cadence is blocked from full mainnet genesis without contacting the server", async () => {
  const f = signerFixture();
  const context = { ...f.context, genesis: "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d" };
  let fetches = 0;
  const reader = new CadenceRecordReader(context, await mkdtemp(join(tmpdir(), "cadence-mainnet-")),
    async () => { fetches++; return Response.json(f.record()); }, () => {}, false);
  assert.deepEqual(await reader.read(0), { config: parseCadence(), source: "none", revision: null });
  assert.equal(fetches, 0);
  await assert.rejects(verifyCadenceRecord(f.record(), context), /cluster_blocked/);
  await assert.rejects(verifyCadenceRecord(f.record(), { ...f.context, genesis: context.genesis.slice(0, -1) }), /wrong_cluster/);
});

test("mixed Network and Genesis rows fail closed as wrong_cluster", async () => {
  const f = signerFixture();
  const mixed = f.record();
  mixed.signed.message = mixed.signed.message.replace("Network: Solana devnet (chain=devnet)",
    "Network: Solana mainnet (chain=mainnet-beta)");
  await assert.rejects(verifyCadenceRecord(mixed, f.context), /wrong_cluster/);
  const reverse = f.record();
  reverse.signed.message = reverse.signed.message.replace(`Genesis: ${f.context.genesis}`,
    "Genesis: 5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d");
  await assert.rejects(verifyCadenceRecord(reverse, f.context), /wrong_cluster/);
});

test("temporary helper-provider failure retains the last good helper record", async () => {
  const f = signerFixture(), directory = await mkdtemp(join(tmpdir(), "cadence-helper-outage-"));
  const helper = generateKeyPairSync("ed25519");
  const helperAddress = address(getBase58Decoder().decode(helper.publicKey.export({ format: "der", type: "spki" }).subarray(-32)));
  const record = f.record();
  const message = record.signed.message.replace(`Signer: ${f.context.recipient}`, `Signer: ${helperAddress}`);
  record.signed = { message, signer: helperAddress,
    signature: getBase58Decoder().decode(sign(null, Buffer.from(message), helper.privateKey)) };
  let available = true;
  const context = { ...f.context, helperExists: async () => {
    if (!available) throw new Error("two providers disagree");
    return true;
  } };
  try {
    const reader = new CadenceRecordReader(context, directory, async () => Response.json(record), () => {});
    assert.equal((await reader.read(0)).source, "server");
    available = false;
    const retained = await reader.read(60_000);
    assert.equal(retained.source, "server-cached");
    assert.equal(retained.config.claimsPerDay, 4);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

// The cleanup ladder through tick: for every journey kind, once its epoch's proof deadline has
// passed, a collected journey and an expired one (no claim was admitted) close every account
// they still hold, one close per transaction, in the ladder's order. The PDA pre-work receipt
// closes only strictly after the proof deadline (ADR 0001); roots and paths after the proof
// window (ADR 0002). Over a fake chain whose close instructions remove the closed account.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { address, generateKeyPairSigner, getAddressEncoder, getBase64Encoder, getCompiledTransactionMessageDecoder,
  getProgramDerivedAddress, getTransactionDecoder, type Address } from "@solana/kit";
import idl from "../idl/coremine.json" with { type: "json" };
import { NativeMiningClient, PROGRAM, type NativeClientOptions } from "../client/native-client.js";
import { deriveNativeTipV1, nativeTipAuthorizationHashV1 } from "../client/tip-v1.js";
import { deriveNativePdaWorkConsentV1 } from "../client/pda-prework-v1.js";
import { prepareNativeAggregateV1 } from "../client/aggregate-v1.js";
import { deriveNativeRootPathV1, deriveNativeRootV1, nativeRootPathBindingV1 } from "../client/root-v1.js";
import { admissionFixture, addressBytes } from "./admission-fixture.js";

const SYSTEM = address("11111111111111111111111111111111");
const camel = (name: string) => name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());
type IdlType = string | { array: [IdlType, number] } | { defined: { name: string } } | { option: IdlType };
/** An IDL account value with every field zero (addresses: the system program). */
function blank(name: string): Record<string, unknown> {
  const type = idl.types.find((entry) => entry.name === name)!.type as { fields: Array<{ name: string; type: IdlType }> };
  const value = (item: IdlType): unknown => typeof item === "string" ? item === "pubkey" ? SYSTEM
    : ["u64", "i64", "u128"].includes(item) ? 0n : 0
    : "array" in item ? Array.from({ length: item.array[1] }, () => value(item.array[0]))
      : "defined" in item ? blank(item.defined.name) : null;
  return Object.fromEntries(type.fields.map((field) => [camel(field.name), value(field.type)]));
}
/** The account each close instruction closes, by its IDL account name. */
const CLOSED: Record<string, string> = { close_native_proof: "verification", close_native_claim: "claim",
  close_native_commitment: "commitment", close_native_tip: "tip_terms", close_native_root: "root",
  close_native_root_path: "membership", close_native_pda_work: "receipt" };

type Kind = "direct" | "paid-tip" | "pda-paid-tip" | "aggregate" | "aggregate-paid-tip" | "aggregate-pda-paid-tip";
/** `uncommitted`: the journey missed its commit window (before the proof deadline). */
async function journey(kind: Kind, phase: "collected" | "expired", cleanupMode?: "atomic-direct-v1", uncommitted = false) {
  const fixture = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  // The epoch's proof deadline, or (uncommitted) just after its commit deadline.
  fixture.clock.unixTimestamp = uncommitted ? 12n : 25n;
  const signer = await generateKeyPairSigner();
  const pda = kind.endsWith("pda-paid-tip"), paid = kind.endsWith("paid-tip");
  const recipient = pda ? (await getProgramDerivedAddress({ programAddress: PROGRAM, seeds: [new Uint8Array([7])] }))[0]
    : signer.address;
  const commitment = "11".repeat(32), transcript = "22".repeat(32);
  const aggregate = kind.startsWith("aggregate") ? { kind: "root" as const, position: 0n, siblings: [new Uint8Array(32).fill(7)] } : undefined;
  const refuse = () => { throw new Error("no admission in cleanup"); };
  const pdaAuthorization = { controller: address("Ed25519SigVerify111111111111111111111111111"),
    admissionInstruction: refuse, rootAdmissionInstruction: refuse };
  const directory = await mkdtemp(join(tmpdir(), "coremine-cleanup-"));
  const options: NativeClientOptions = { rpc: fixture.rpc, boundaryRpcs: fixture.boundaryRpcs, signer, currency: fixture.currency,
    epoch: fixture.epoch, recipient, directory, minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n,
    recoverRent: true, ...(cleanupMode ? { cleanupMode } : {}), ...(aggregate ? { aggregate } : {}),
    ...(paid && !pda ? { paidTip: { amount: 2n, payee: null } } : {}),
    ...(pda ? { paidTip: { amount: 2n, payee: null, pdaAuthorization } } : {}) };
  const client = await NativeMiningClient.open(options);
  const state = Reflect.get(client, "checkpoint") as Record<string, unknown>;
  if (!uncommitted) Object.assign(state, { commitment, transcript, ...(phase === "collected" ? { collected: true } : {}) });
  await client.store.save(state as never);
  const seed = (fixture.program.coder.accounts.decode("nativeEpoch", Buffer.from(fixture.bank.get(fixture.epoch)!.data[0], "base64")) as { seed: Array<number> }).seed;
  const pdaAddress = async (...seeds: Array<Uint8Array>) => (await getProgramDerivedAddress({ programAddress: PROGRAM, seeds }))[0];
  const text = (value: string) => new TextEncoder().encode(value);
  const verification = await pdaAddress(text("native-proof"), addressBytes(fixture.currency), addressBytes(fixture.epoch),
    addressBytes(signer.address), Buffer.from(transcript, "hex"));
  const claim = await pdaAddress(text("native-claim"), addressBytes(fixture.epoch), addressBytes(recipient));
  const common = { currency: fixture.currency, epoch: fixture.epoch, rentRecipient: signer.address, expires: 25n };
  const put = async (key: Address, name: string, fields: Record<string, unknown>) => {
    const type = name[0]!.toUpperCase() + name.slice(1);
    fixture.setAccount(key, PROGRAM, false, new Uint8Array(await fixture.program.coder.accounts.encode(name, { ...blank(type), ...fields })));
  };
  const accounts = new Map<string, Address>();
  if (!uncommitted) await put(verification, "nativeVerification", { ...common, recipient, seed, number: 1n,
    core: { ...blank("Verification"), authority: signer.address, verified: 1n, transcript: Array.from(Buffer.from(transcript, "hex")) } });
  if (!uncommitted) accounts.set("verification", verification);
  if (uncommitted) {
    // Nothing recorded yet.
  } else if (aggregate) {
    const prepared = prepareNativeAggregateV1(aggregate, Buffer.from(commitment, "hex"));
    const root = await deriveNativeRootV1(PROGRAM, fixture.epoch, prepared.value);
    const genesis = (fixture.program.coder.accounts.decode("nativeCurrency", Buffer.from(fixture.bank.get(fixture.currency)!.data[0], "base64")) as { genesis: Array<number> }).genesis;
    const domain = { genesis: new Uint8Array(genesis), miningProgram: PROGRAM, currency: fixture.currency, epoch: fixture.epoch,
      number: 1n, recipient };
    const binding = nativeRootPathBindingV1(domain, verification, Buffer.from(transcript, "hex"), root, prepared.value,
      signer.address, aggregate.position, prepared.siblings, paid ? 2n : 0n, null);
    const membership = await deriveNativeRootPathV1(PROGRAM, verification, signer.address, binding.binding);
    await put(root, "nativeRoot", { ...common, value: Array.from(prepared.value), registered: 1n });
    await put(membership, "nativeRootPath", { ...common, authority: signer.address, verification, recipient, root });
    accounts.set("root", root).set("membership", membership);
  } else {
    const key = await pdaAddress(text("native-commit"), addressBytes(fixture.epoch), Buffer.from(commitment, "hex"));
    await put(key, "nativeCommitment", { ...common, value: Array.from(Buffer.from(commitment, "hex")), registered: 1n });
    accounts.set("commitment", key);
  }
  if (phase === "collected") {
    await put(claim, "nativeClaim", { ...common, recipient, admitted: paid ? 2n : 1n, collected: 1n });
    accounts.set("claim", claim);
    if (paid) {
      const tip = await deriveNativeTipV1(claim, PROGRAM);
      await put(tip, "nativeTip", { ...common, claim, recipient, paidTo: pda ? recipient : signer.address, tip: 2n, settled: 1n });
      accounts.set("tip_terms", tip);
    }
  }
  if (pda) {
    const receipt = await deriveNativePdaWorkConsentV1(PROGRAM, fixture.currency, fixture.epoch, recipient);
    // The recipient's genuine pre-work consent for these exact terms (ADR 0001).
    const currency = fixture.program.coder.accounts.decode("nativeCurrency", Buffer.from(fixture.bank.get(fixture.currency)!.data[0], "base64")) as { genesis: Array<number> };
    const authorization = nativeTipAuthorizationHashV1({ genesis: new Uint8Array(currency.genesis), miningProgram: PROGRAM,
      currency: fixture.currency, epoch: fixture.epoch, number: 1n, recipient }, 2n, null);
    await put(receipt, "nativePdaWorkConsent", { ...common, recipient, controller: pdaAuthorization.controller, seed, number: 1n,
      proofDeadline: 25n, authorization: Array.from(authorization), createdTime: 2n, createdSlot: 1n });
    accounts.set("receipt", receipt);
  }
  const closes: Array<string> = [];
  fixture.serveChain(undefined, (wire, signature) => {
    const message = getCompiledTransactionMessageDecoder().decode(getTransactionDecoder().decode(getBase64Encoder().encode(wire)).messageBytes);
    if (message.version !== 0) throw new Error("version 0 only");
    const names: Array<string> = [];
    for (const item of message.instructions) {
      const entry = idl.instructions.find((candidate) => message.staticAccounts[item.programAddressIndex] === PROGRAM
        && candidate.discriminator.every((value, index) => item.data?.[index] === value));
      if (!entry || !(entry.name in CLOSED)) continue;
      const position = entry.accounts.findIndex((account) => account.name === CLOSED[entry.name]);
      fixture.bank.delete(message.staticAccounts[item.accountIndices![position]!]!);
      names.push(entry.name);
    }
    closes.push(names.join("+"));
    fixture.statuses.set(signature, { slot: 64, confirmations: null, err: null, confirmationStatus: "finalized" });
  });
  /** Ticks until the journey stops closing; returns its last state. */
  const run = async () => {
    let state = "";
    for (let ticks = 0; ticks < 30; ticks++) {
      state = await client.tick();
      if (!["pending", "submitted"].includes(state)) return state;
    }
    assert.fail(`no end after 30 ticks: ${closes.join(", ")}`);
  };
  const open = () => [...accounts].filter(([, key]) => fixture.bank.has(key)).map(([name]) => name);
  return { fixture, closes, run, open, dispose: () => rm(directory, { recursive: true, force: true }) };
}

const P = "close_native_proof", C = "close_native_claim", M = "close_native_commitment", T = "close_native_tip",
  R = "close_native_root", RP = "close_native_root_path", W = "close_native_pda_work";
for (const [kind, phase, order, end] of [
  ["direct", "collected", [P, C, M], "closed"],
  ["paid-tip", "collected", [P, T, C, M], "closed"],
  ["pda-paid-tip", "collected", [P, T, C, M], "closed"],
  ["aggregate", "collected", [RP, P, C, R], "closed"],
  ["aggregate-paid-tip", "collected", [RP, P, T, C, R], "closed"],
  ["aggregate-pda-paid-tip", "collected", [RP, P, T, C, R], "closed"],
  ["direct", "expired", [P, M], "expired"],
  ["paid-tip", "expired", [P, M], "expired"],
  ["pda-paid-tip", "expired", [P, M], "expired"],
  ["aggregate", "expired", [RP, P, R], "expired"],
  ["aggregate-paid-tip", "expired", [RP, P, R], "expired"],
  ["aggregate-pda-paid-tip", "expired", [RP, P, R], "expired"],
] as const) {
  test(`${phase === "expired" ? "an" : "a"} ${phase} ${kind} journey closes every account it holds: ${order.join(", ")}`, async () => {
    const item = await journey(kind, phase);
    try {
      if (kind.endsWith("pda-paid-tip")) {
        // At the proof deadline everything but the pre-work receipt closes; the receipt waits.
        assert.equal(await item.run(), "waiting-finality");
        assert.deepEqual(item.closes, order);
        assert.deepEqual(item.open(), ["receipt"]);
        item.fixture.clock.unixTimestamp = 26n;
        assert.equal(await item.run(), end);
        assert.deepEqual(item.closes, [...order, W]);
      } else {
        assert.equal(await item.run(), end);
        assert.deepEqual(item.closes, order);
      }
      assert.deepEqual(item.open(), [], "no rent stays locked");
      assert.equal(await item.run(), end, "a finished journey stays finished");
    } finally { await item.dispose(); }
  });
}

test("atomic direct cleanup closes the same accounts in one transaction, in the ladder's order", async () => {
  const item = await journey("direct", "collected", "atomic-direct-v1");
  try {
    assert.equal(await item.run(), "closed");
    assert.deepEqual(item.closes, [[P, C, M].join("+")]);
    assert.deepEqual(item.open(), []);
  } finally { await item.dispose(); }
});

test("a PDA journey that missed its commit window keeps its pre-work receipt only until it may close", async () => {
  const item = await journey("pda-paid-tip", "expired", undefined, true);
  try {
    // Before the proof deadline the receipt may not close (ADR 0001): the journey waits, not leaks.
    assert.equal(await item.run(), "waiting-finality");
    assert.deepEqual(item.closes, []);
    item.fixture.clock.unixTimestamp = 25n;
    assert.equal(await item.run(), "waiting-finality", "not at the proof deadline itself");
    item.fixture.clock.unixTimestamp = 26n;
    assert.equal(await item.run(), "expired");
    assert.deepEqual(item.closes, [W]);
    assert.deepEqual(item.open(), []);
  } finally { await item.dispose(); }
});

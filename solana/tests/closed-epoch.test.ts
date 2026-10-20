// A journey resumes after anyone closed its epoch's account (close_native_epoch is
// permissionless once every claim is collected and the proof deadline has passed). The
// closed-epoch predicate (Track B's lifecycle::epoch_closed): epoch `number` is closed when
// 0 < number <= latest_epoch and its canonical PDA holds no Mine-owned NativeEpoch. The journey
// must not refuse every tick (a restart loop under systemd): it reconciles what it sent,
// closes what it holds and ends `closed` (collected) or `expired`.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { address, generateKeyPairSigner, getBase64Encoder, getCompiledTransactionMessageDecoder,
  getProgramDerivedAddress, getTransactionDecoder, type Address } from "@solana/kit";
import idl from "../idl/coremine.json" with { type: "json" };
import { NativeAdmittedDeploymentV1, openNativeMiningV1, PROGRAM, type NativeMiningClient } from "../client/native-client.js";
import { epochClosedV1 } from "../client/admitted-deployment.js";
import { admissionFixture, addressBytes, blank } from "./admission-fixture.js";

const CLOSES: Record<string, string> = { close_native_proof: "verification", close_native_claim: "claim",
  close_native_commitment: "commitment" };

test("the closed-epoch predicate: absent (or not a Mine epoch) and numbered no later than the latest epoch", () => {
  const epoch = { number: 3n } as Parameters<typeof epochClosedV1>[2];
  for (const [latest, number, account, closed] of [
    [5n, 3n, undefined, true], [5n, 5n, undefined, true], [5n, 6n, undefined, false], [5n, 0n, undefined, false],
    [5n, 3n, epoch, false], [0n, 1n, undefined, false],
  ] as const) assert.equal(epochClosedV1(latest, number, account), closed, `${latest} ${number} ${account ? "held" : "absent"}`);
});

type Held = "nothing" | "work" | "collected" | "pending" | "uncollected";
async function resume(held: Held, leftover: "absent" | "lamports" | "latest-absent" = "absent") {
  const fixture = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  const closes: Array<string> = [];
  fixture.serveChain(undefined, (wire, signature) => {
    const message = getCompiledTransactionMessageDecoder().decode(getTransactionDecoder().decode(getBase64Encoder().encode(wire)).messageBytes);
    if (message.version !== 0) throw new Error("version 0 only");
    for (const item of message.instructions) {
      const entry = idl.instructions.find((candidate) => message.staticAccounts[item.programAddressIndex] === PROGRAM
        && candidate.discriminator.every((value, index) => item.data?.[index] === value));
      if (!entry || !(entry.name in CLOSES)) continue;
      fixture.bank.delete(message.staticAccounts[item.accountIndices![entry.accounts.findIndex((account) => account.name === CLOSES[entry.name])]!]!);
      closes.push(entry.name);
    }
    fixture.statuses.set(signature, { slot: 64, confirmations: null, err: null, confirmationStatus: "finalized" });
  });
  const signer = await generateKeyPairSigner();
  const directory = await mkdtemp(join(tmpdir(), "coremine-closed-epoch-"));
  const { epoch: _, ...admission } = fixture.options;
  const base = { ...admission, signer, recipient: signer.address, directory, expectedGenesis: PROGRAM,
    minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n, recoverRent: true, cleanupMode: "atomic-direct-v1" as const,
    miningBudget: { maximumFeeLamports: 100000n, maximumRentLamports: 100000000n, reserveLamports: 1n } };
  // The journey selects epoch 1 and mines it.
  const opened = await openNativeMiningV1({ ...base, deployment: NativeAdmittedDeploymentV1.create(fixture.options) });
  assert.equal(opened.phase, "mining");
  if (opened.phase !== "mining") return assert.fail();
  const commitment = "11".repeat(32), transcript = "22".repeat(32);
  const state = Reflect.get(opened.client, "checkpoint") as Record<string, unknown>;
  const text = (value: string) => new TextEncoder().encode(value);
  const pda = async (...seeds: Array<Uint8Array>) => (await getProgramDerivedAddress({ programAddress: PROGRAM, seeds }))[0];
  const put = async (key: Address, name: string, fields: Record<string, unknown>) => fixture.setAccount(key, PROGRAM, false,
    new Uint8Array(await fixture.program.coder.accounts.encode(name, { ...blank(name[0]!.toUpperCase() + name.slice(1)), ...fields })));
  const common = { currency: fixture.currency, epoch: fixture.epoch, rentRecipient: signer.address, expires: 25n };
  const accounts = new Map<string, Address>();
  if (held !== "nothing") {
    Object.assign(state, { commitment, transcript });
    const verification = await pda(text("native-proof"), addressBytes(fixture.currency), addressBytes(fixture.epoch),
      addressBytes(signer.address), Buffer.from(transcript, "hex"));
    const committed = await pda(text("native-commit"), addressBytes(fixture.epoch), Buffer.from(commitment, "hex"));
    await put(verification, "nativeVerification", { ...common, recipient: signer.address, number: 1n,
      core: { ...blank("Verification"), authority: signer.address, verified: 1n } });
    await put(committed, "nativeCommitment", { ...common, value: Array.from(Buffer.from(commitment, "hex")), registered: 1n });
    accounts.set("verification", verification).set("commitment", committed);
  }
  if (held === "collected" || held === "uncollected") {
    const claim = await pda(text("native-claim"), addressBytes(fixture.epoch), addressBytes(signer.address));
    await put(claim, "nativeClaim", { ...common, recipient: signer.address, admitted: 1n, collected: held === "collected" ? 1n : 0n });
    accounts.set("claim", claim);
  }
  if (held === "pending") {
    // A transaction sent before the close; it landed.
    state.pending = { action: "advance:3", signature: "5".repeat(87), wireBase64: "AA==", lastValidBlockHeight: "1000" };
    state.miningReservationV1 = { version: 1, action: "advance:3", advance: false };
    fixture.statuses.set("5".repeat(87), { slot: 64, confirmations: null, err: null, confirmationStatus: "finalized" });
  }
  await opened.client.store.save(state as never);
  // Anyone closes epoch 1 once the next epoch has started and the proof window is over.
  const epoch1 = fixture.program.coder.accounts.decode("nativeEpoch", Buffer.from(fixture.bank.get(fixture.epoch)!.data[0], "base64")) as Record<string, unknown>;
  const epoch2 = await pda(text("native-epoch"), addressBytes(fixture.currency), Uint8Array.from([2, 0, 0, 0, 0, 0, 0, 0]));
  await put(epoch2, "nativeEpoch", { ...epoch1, number: 2n, commitDeadline: 41n, proofDeadline: 55n });
  const currency = fixture.program.coder.accounts.decode("nativeCurrency", Buffer.from(fixture.bank.get(fixture.currency)!.data[0], "base64")) as Record<string, unknown>;
  if (leftover !== "latest-absent")
    await put(fixture.currency, "nativeCurrency", { ...currency, latestEpoch: 2n, seededCount: 2n, lastSeededEpoch: 2n });
  if (leftover !== "lamports") fixture.bank.delete(fixture.epoch);
  // Lamports sent to the emptied address make it a System-owned account with no data.
  else fixture.bank.set(fixture.epoch, { owner: address("11111111111111111111111111111111"), executable: false, lamports: 7n,
    data: ["", "base64"], space: 0n });
  fixture.clock.unixTimestamp = 30n;
  /** The worker restarts: a new run's admitted deployment reopens the journey. */
  const restart = () => openNativeMiningV1({ ...base, deployment: NativeAdmittedDeploymentV1.create(fixture.options) });
  const run = async (client: NativeMiningClient) => {
    for (let ticks = 0; ticks < 20; ticks++) {
      const result = await client.tick();
      if (!["pending", "submitted"].includes(result)) return result;
    }
    assert.fail("no end after 20 ticks");
  };
  const open = () => [...accounts].filter(([, key]) => fixture.bank.has(key)).map(([name]) => name);
  return { restart, run, closes, open, fixture, dispose: () => rm(directory, { recursive: true, force: true }) };
}

for (const [held, leftover, end, closes] of [
  ["nothing", "absent", "expired", []],
  ["work", "absent", "expired", ["close_native_proof", "close_native_commitment"]],
  ["work", "lamports", "expired", ["close_native_proof", "close_native_commitment"]],
  ["collected", "absent", "closed", ["close_native_proof", "close_native_claim", "close_native_commitment"]],
  ["pending", "absent", "expired", ["close_native_proof", "close_native_commitment"]],
] as const) {
  test(`a journey holding ${held} resumes after its epoch was closed (${leftover}) and ends ${end}`, async () => {
    const item = await resume(held, leftover);
    try {
      const resumed = await item.restart();
      assert.equal(resumed.phase, "mining", "the closed epoch's journey reopens instead of refusing");
      if (resumed.phase !== "mining") return;
      assert.equal(await item.run(resumed.client), end);
      assert.deepEqual(item.closes, closes);
      assert.deepEqual(item.open(), [], "no rent stays locked");
      // A later restart finds the same finished journey, not a refusal.
      const again = await item.restart();
      assert.equal(again.phase === "mining" ? await again.client.tick() : again.phase, end);
    } finally { await item.dispose(); }
  });
}

test("an uncollected claim under a closed epoch is a hard error, not a quiet finish", async () => {
  const item = await resume("uncollected");
  try {
    const resumed = await item.restart();
    assert.equal(resumed.phase, "mining");
    if (resumed.phase === "mining") await assert.rejects(resumed.client.tick(), /uncollected claim/);
  } finally { await item.dispose(); }
});

test("an absent latest epoch is an inconsistent chain, never a closed epoch", async () => {
  // close_native_epoch never closes the latest epoch.
  const item = await resume("work", "latest-absent");
  try {
    await assert.rejects(item.restart(), /latest native epoch account is absent: an inconsistent or lagging read/);
    assert.deepEqual(item.closes, []);
  } finally { await item.dispose(); }
});

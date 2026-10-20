// Two miners race to start the same epoch through stepNativeEpochV1, over a fake chain whose
// start_epoch creates the epoch account once: the second start refuses as the system program
// does (AccountAlreadyInUse inside start_epoch). The loser rereads instead of retaining a
// failure, whether it lost in simulation or after its transaction landed.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { address, generateKeyPairSigner, getBase64Encoder, getCompiledTransactionMessageDecoder,
  getProgramDerivedAddress, getTransactionDecoder, type KeyPairSigner } from "@solana/kit";
import type { IdlAccounts } from "@anchor-lang/core";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { NativeAdmittedDeploymentV1, PROGRAM, stepNativeEpochV1 } from "../client/native-client.js";
import { admissionFixture, addressBytes, type AdmissionFixture } from "./admission-fixture.js";

const START = idl.instructions.find((entry) => entry.name === "start_epoch")!.discriminator;
/** The fee payer and whether the transaction starts an epoch. */
function decode(wireBase64: string) {
  const message = getCompiledTransactionMessageDecoder().decode(
    getTransactionDecoder().decode(getBase64Encoder().encode(wireBase64)).messageBytes);
  if (message.version !== 0) throw new Error("mining transactions are version 0 messages");
  const starts = message.instructions.some((item) => message.staticAccounts[item.programAddressIndex] === PROGRAM
    && START.every((value, index) => item.data?.[index] === value));
  return { payer: message.staticAccounts[0]!, starts };
}
/** A chain where the first epoch's commitment window is over, so both miners start epoch 2. */
async function race() {
  const fixture = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), true);
  fixture.clock.unixTimestamp = 12n;
  const [second] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [new TextEncoder().encode("native-epoch"), addressBytes(fixture.currency), Uint8Array.from([2, 0, 0, 0, 0, 0, 0, 0])] });
  /** start_epoch as the program runs it: the epoch account is created once. */
  const startEpoch = async () => {
    const decodeAccount = <T>(name: "nativeEpoch" | "nativeCurrency", key: typeof second) =>
      fixture.program.coder.accounts.decode<T>(name, Buffer.from(fixture.bank.get(key)!.data[0], "base64"));
    const epoch = decodeAccount<IdlAccounts<Solana>["nativeEpoch"]>("nativeEpoch", fixture.epoch);
    fixture.setAccount(second, PROGRAM, false, new Uint8Array(await fixture.program.coder.accounts.encode("nativeEpoch",
      { ...epoch, number: 2n, startSlot: 64n, seed: new Array<number>(32).fill(0), commitDeadline: 22n, proofDeadline: 36n })));
    const currency = decodeAccount<IdlAccounts<Solana>["nativeCurrency"]>("nativeCurrency", fixture.currency);
    fixture.setAccount(fixture.currency, PROGRAM, false, new Uint8Array(await fixture.program.coder.accounts.encode(
      "nativeCurrency", { ...currency, latestEpoch: 2n })));
  };
  const lost = { InstructionError: [2, { Custom: 0 }] };
  return { fixture, second, startEpoch, lost, exists: () => fixture.bank.has(second) };
}
async function miner(fixture: AdmissionFixture, root: string, name: string) {
  const signer = await generateKeyPairSigner();
  const directory = join(root, name);
  const deployment = NativeAdmittedDeploymentV1.create(fixture.options);
  const step = () => stepNativeEpochV1({ rpc: fixture.rpc, signer, currency: fixture.currency, expectedGenesis: PROGRAM,
    directory, deployment, maximumPriorityMicroLamports: 0n, maximumTransactionFeeLamports: 100000n,
    maximumEpochRentLamports: 100000000n, balanceReserveLamports: 1n });
  const journal = async () => JSON.parse(await readFile(join(directory, "epoch-bootstrap-v1.json"), "utf8")) as {
    pending?: { action: string }; failure?: string; completedActions: Array<string>; failedActions?: Array<string> };
  return { signer, step, journal };
}

test("a miner whose start loses in simulation rereads and waits instead of failing", async () => {
  const { fixture, startEpoch, lost, exists } = await race();
  const root = await mkdtemp(join(tmpdir(), "coremine-race-"));
  try {
    let winnerSent!: () => void;
    const sent = new Promise<void>((done) => { winnerSent = done; });
    const a = await miner(fixture, root, "a"), b = await miner(fixture, root, "b");
    fixture.serveChain(async (wire) => {
      const { payer, starts } = decode(wire);
      // B read the chain before A's start landed, and simulates after it.
      if (payer === b.signer.address) await sent;
      return starts && exists() ? lost : null;
    }, (wire, signature) => {
      const { payer, starts } = decode(wire);
      if (payer !== a.signer.address || !starts) return;
      void startEpoch().then(() => {
        fixture.statuses.set(signature, { slot: 64, confirmations: null, err: null, confirmationStatus: "finalized" });
        winnerSent();
      });
    });
    const [first, second] = await Promise.all([a.step(), b.step()]);
    assert.deepEqual([first.state, first.nextAction, first.epochNumber], ["pending", "refresh", "2"]);
    assert.deepEqual([second.state, second.nextAction, second.epochNumber], ["pending", "retry-later", "2"]);
    const loser = await b.journal();
    assert.equal(loser.failure, undefined);
    assert.equal(loser.pending, undefined);
    assert.equal(fixture.sent.filter((wire) => decode(wire).payer === b.signer.address).length, 0, "the loser signs nothing");
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("a miner whose start lands second retires it as a lost race and rereads", async () => {
  const { fixture, startEpoch, lost, exists } = await race();
  const root = await mkdtemp(join(tmpdir(), "coremine-race-"));
  try {
    // Both simulate before either start lands; then both send.
    let simulated = 0, both!: () => void;
    const together = new Promise<void>((done) => { both = done; });
    const a = await miner(fixture, root, "a"), b = await miner(fixture, root, "b");
    fixture.serveChain(async () => {
      if (++simulated === 2) both();
      await together;
      return null;
    }, (wire, signature) => {
      if (!decode(wire).starts) return;
      const loses = exists();
      fixture.statuses.set(signature, { slot: 64, confirmations: null, err: loses ? lost : null, confirmationStatus: "finalized" });
      if (!loses) void startEpoch();
    });
    const results = await Promise.all([a.step(), b.step()]);
    assert.deepEqual(results.map((item) => item.state), ["pending", "pending"]);
    await new Promise((done) => setImmediate(done));
    // The next step of each: the winner finalizes its start, the loser retires its failed start.
    for (const item of [a, b]) {
      const next = await item.step();
      assert.equal(next.state, "pending");
      const journal = await item.journal();
      assert.equal(journal.failure, undefined, "a lost race is not a retained failure");
      assert.equal(journal.pending, undefined);
    }
    const journals = [await a.journal(), await b.journal()];
    assert.deepEqual(journals.map((item) => item.completedActions.length + (item.failedActions?.length ?? 0)), [1, 1]);
    assert.equal(journals.filter((item) => item.failedActions?.[0] === "epoch-start:2").length, 1, "exactly one start lost");
  } finally { await rm(root, { recursive: true, force: true }); }
});

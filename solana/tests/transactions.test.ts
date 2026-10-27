import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  address,
  createSolanaRpcFromTransport,
  generateKeyPairSigner,
  getTransactionDecoder,
  getCompiledTransactionMessageDecoder,
  type Instruction,
  type KeyPairSigner,
  type TransactionSigner,
  type TransactionModifyingSigner,
  type RpcTransport,
} from "@solana/kit";
import {
  CheckpointStore,
  type JourneyCheckpoint,
} from "../client/checkpoint.js";
import {
  DurableTransactions,
  NativeBudgetRefusal,
  SimulationRefused,
  type NativeSubmissionBudget,
} from "../client/transactions.js";
import { PROGRAM } from "../client/native-client.js";
import { epochRaceWonByAnotherV1, landedRefusalV1, refusalReactionV1 } from "../client/refusals.js";
import idl from "../idl/coremine.json" with { type: "json" };

test("simulation refusal preserves its original error and returned program logs", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-simulation-error-"));
  try {
    const signer = await generateKeyPairSigner();
    const transport: RpcTransport = async <TResponse>({
      payload,
    }: Parameters<RpcTransport>[0]): Promise<TResponse> => {
      const request = payload as { method: string; id: string };
      let result: unknown;
      switch (request.method) {
        case "getLatestBlockhash":
          result = {
            context: { slot: 1 },
            value: {
              blockhash: "11111111111111111111111111111112",
              lastValidBlockHeight: 100,
            },
          };
          break;
        case "getRecentPrioritizationFees":
          result = [];
          break;
        case "simulateTransaction":
          result = {
            context: { slot: 1 },
            value: {
              err: { InstructionError: [2, { Custom: 6008 }] },
              logs: ["distinctive simulation failure context"],
              unitsConsumed: 1234,
            },
          };
          break;
        default:
          throw new Error(`unexpected RPC ${request.method}`);
      }
      return { jsonrpc: "2.0", id: request.id, result } as TResponse;
    };
    const rpc = createSolanaRpcFromTransport(transport);
    const state = {
      version: 1 as const,
      binding: "diagnostic",
      completedActions: [],
    };
    const tx = new DurableTransactions(
      rpc,
      signer,
      new CheckpointStore(directory),
      state,
      0n,
    );
    await assert.rejects(
      tx.submit("late-proof", {
        programAddress: address("11111111111111111111111111111111"),
        accounts: [],
        data: new Uint8Array(),
      }),
      (error) => {
        assert.ok(error instanceof Error);
        assert.match(error.message, /6008/);
        assert.match(error.message, /distinctive simulation failure context/);
        return true;
      },
    );
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

const upload: Instruction = {
  programAddress: address("11111111111111111111111111111111"),
  accounts: [],
  data: new Uint8Array(),
};

async function recoveryFixture(budget?: NativeSubmissionBudget,
  decorateSigner?: (original: KeyPairSigner) => TransactionSigner) {
  const directory = await mkdtemp(join(tmpdir(), "coremine-recovery-"));
  const original = await generateKeyPairSigner();
  let signCalls = 0;
  const signer: KeyPairSigner = {
    ...original,
    signTransactions: async (...args) => {
      signCalls += 1;
      return original.signTransactions(...args);
    },
  };
  const state: JourneyCheckpoint = {
    version: 1,
    binding: "recovery",
    completedActions: [],
  };
  const store = new CheckpointStore(directory);
  const control = {
    status: null as unknown,
    /** The status the signature reaches while the finalized bank is read (a landing that
     * races the expiry check). */
    statusAtBank: undefined as unknown,
    /** The slot of the node that answers status reads. */
    statusSlot: 1_000_000,
    height: 99,
    slot: 200,
    simulationError: null as unknown,
    unitsConsumed: 1000,
    probes: new Array<{ wire: string; sigVerify: boolean }>(),
    sent: new Array<string>(),
    feeQuote: 5001 as number | null,
    balance: 100000,
    quotedMessages: new Array<string>(),
  };
  const transport: RpcTransport = async <TResponse>({
    payload,
  }: Parameters<RpcTransport>[0]): Promise<TResponse> => {
    const request = payload as {
      method: string;
      id: string;
      params: Array<unknown>;
    };
    let result: unknown;
    switch (request.method) {
      case "getLatestBlockhash":
        result = {
          context: { slot: 1 },
          value: {
            blockhash: "11111111111111111111111111111112",
            lastValidBlockHeight: 100,
          },
        };
        break;
      case "getRecentPrioritizationFees":
        result = [];
        break;
      case "simulateTransaction": {
        const config = request.params[1] as { sigVerify: boolean };
        control.probes.push({
          wire: String(request.params[0]),
          sigVerify: config.sigVerify,
        });
        result = {
          context: { slot: 1 },
          value: {
            err: control.simulationError,
            unitsConsumed: control.unitsConsumed,
            logs: ["simulation context"],
          },
        };
        break;
      }
      case "getFeeForMessage":
        control.quotedMessages.push(String(request.params[0]));
        result = { context: { slot: control.slot }, value: control.feeQuote };
        break;
      case "getBalance":
        result = { context: { slot: control.slot }, value: control.balance };
        break;
      case "getSignatureStatuses":
        result = { context: { slot: control.statusSlot }, value: [control.status] };
        break;
      case "getBlockHeight":
        result = control.height;
        break;
      case "getEpochInfo":
        if (control.statusAtBank !== undefined) control.status = control.statusAtBank;
        result = {
          absoluteSlot: control.slot,
          blockHeight: control.height,
          epoch: 0,
          slotIndex: control.slot,
          slotsInEpoch: 1000,
          transactionCount: 1,
        };
        break;
      case "sendTransaction": {
        // A broadcast must already have its exact wire fsynced in the journal.
        const saved = await store.load(state.binding);
        assert.equal(request.params[0], saved.pending?.wireBase64);
        control.sent.push(String(request.params[0]));
        result = saved.pending?.signature;
        break;
      }
      default:
        throw new Error(`unexpected RPC ${request.method}`);
    }
    return { jsonrpc: "2.0", id: request.id, result } as TResponse;
  };
  const transactions = new DurableTransactions(
    createSolanaRpcFromTransport(transport),
    decorateSigner ? decorateSigner(signer) : signer,
    store,
    state,
    0n,
    budget,
  );
  return {
    control,
    state,
    store,
    transactions,
    signCalls: () => signCalls,
    dispose: () => rm(directory, { recursive: true, force: true }),
  };
}

test("simulation receives unsigned bytes and a refusal never invokes the signer", async () => {
  const fixture = await recoveryFixture();
  try {
    fixture.control.simulationError = {
      InstructionError: [2, { Custom: 6008 }],
    };
    await assert.rejects(fixture.transactions.submit("upload", upload), /6008/);
    assert.equal(
      fixture.signCalls(),
      0,
      "simulation must not expose a broadcastable signature",
    );
    assert.equal(fixture.control.probes.length, 1);
    assert.equal(fixture.control.probes[0].sigVerify, false);
    const probe = getTransactionDecoder().decode(
      Buffer.from(fixture.control.probes[0].wire, "base64"),
    );
    assert.ok(
      Object.values(probe.signatures).every(
        (bytes) => bytes === null || bytes.every((byte) => byte === 0),
      ),
    );
    assert.equal(fixture.state.pending, undefined);
    assert.equal(fixture.control.sent.length, 0);
  } finally {
    await fixture.dispose();
  }
});

test("confirmed upload rollback retains the same journaled wire until finalized", async () => {
  const fixture = await recoveryFixture();
  try {
    assert.equal(
      await fixture.transactions.submit("upload-0", upload),
      "pending",
    );
    const pending = { ...fixture.state.pending! };
    fixture.control.status = {
      slot: 1,
      confirmations: 1,
      err: null,
      confirmationStatus: "confirmed",
    };
    assert.equal(await fixture.transactions.reconcile(false), "pending");
    assert.deepEqual(fixture.state.pending, pending);
    assert.deepEqual(fixture.state.completedActions, []);
    // The confirmed fork disappears while the original blockhash remains live.
    fixture.control.status = null;
    fixture.control.height = 100;
    assert.equal(
      await fixture.transactions.submit("upload-replacement", upload),
      "pending",
    );
    assert.deepEqual(fixture.state.pending, pending);
    assert.equal(fixture.signCalls(), 1);
    assert.equal(fixture.control.sent.length, 2);
    assert.ok(
      fixture.control.sent.every((wire) => wire === pending.wireBase64),
    );
    fixture.control.status = {
      slot: 2,
      confirmations: null,
      err: null,
      confirmationStatus: "finalized",
    };
    assert.equal(await fixture.transactions.reconcile(), "finalized");
    assert.equal(fixture.state.pending, undefined);
    assert.deepEqual(fixture.state.completedActions, ["upload-0"]);
    assert.equal(fixture.state.minimumContextSlot, "2");
    assert.equal(
      (await fixture.store.load(fixture.state.binding)).minimumContextSlot,
      "2",
    );
    assert.deepEqual(
      (await fixture.store.load(fixture.state.binding)).completedActions,
      ["upload-0"],
    );
    assert.equal(fixture.signCalls(), 1);
  } finally {
    await fixture.dispose();
  }
});

test("provisional failure is not terminal and live signatures expire only beyond finalized lifetime", async () => {
  const fixture = await recoveryFixture();
  try {
    await fixture.transactions.submit("upload", upload);
    fixture.control.status = {
      slot: 1,
      confirmations: 1,
      err: { InstructionError: [2, { Custom: 6008 }] },
      confirmationStatus: "confirmed",
    };
    assert.equal(await fixture.transactions.reconcile(false), "pending");
    assert.equal(fixture.state.failure, undefined);
    fixture.control.status = null;
    fixture.control.height = 100;
    assert.equal(await fixture.transactions.reconcile(false), "pending");
    assert.ok(fixture.state.pending);
    fixture.control.height = 101;
    assert.equal(await fixture.transactions.reconcile(false), "expired");
    assert.equal(fixture.state.pending, undefined);
    assert.equal(fixture.state.minimumContextSlot, "200");
    assert.equal(
      (await fixture.store.load(fixture.state.binding)).minimumContextSlot,
      "200",
    );
    assert.deepEqual(fixture.state.completedActions, []);
    assert.equal(fixture.signCalls(), 1);
  } finally {
    await fixture.dispose();
  }
});

test("a signature that finalizes while expiry is checked is recorded as landed, not expired", async () => {
  const fixture = await recoveryFixture();
  try {
    await fixture.transactions.submit("upload", upload);
    // The first status read sees nothing (a lagging node, or not yet landed); by the time the
    // finalized bank is past the lifetime, the transaction has finalized in it.
    fixture.control.status = null;
    fixture.control.height = 101;
    fixture.control.statusAtBank = { slot: 150, confirmations: null, err: null, confirmationStatus: "finalized" };
    assert.equal(await fixture.transactions.reconcile(false), "finalized");
    assert.deepEqual(fixture.state.completedActions, ["upload"]);
    assert.equal(fixture.state.pending, undefined);
    // Later reads are fenced at the slot where it landed.
    assert.equal(fixture.state.minimumContextSlot, "150");
  } finally {
    await fixture.dispose();
  }
});

test("a status recheck from a node behind the expiry bank keeps the signature pending", async () => {
  const fixture = await recoveryFixture();
  try {
    await fixture.transactions.submit("upload", upload);
    fixture.control.status = null;
    fixture.control.height = 101;
    // The bank is at slot 200; the node answering the recheck has only reached slot 150.
    fixture.control.statusSlot = 150;
    assert.equal(await fixture.transactions.reconcile(false), "pending");
    assert.ok(fixture.state.pending);
    // Once a node at or past the bank also sees nothing, the signature has expired.
    fixture.control.statusSlot = 200;
    assert.equal(await fixture.transactions.reconcile(false), "expired");
    assert.equal(fixture.state.pending, undefined);
  } finally {
    await fixture.dispose();
  }
});

test("finalized read fences never regress on older receipts or expiry banks", async () => {
  const fixture = await recoveryFixture();
  try {
    fixture.state.minimumContextSlot = "300";
    await fixture.transactions.submit("upload", upload);
    fixture.control.status = {
      slot: 250,
      confirmations: null,
      err: null,
      confirmationStatus: "finalized",
    };
    assert.equal(await fixture.transactions.reconcile(), "finalized");
    assert.equal(fixture.state.minimumContextSlot, "300");
    fixture.control.status = null;
    await fixture.transactions.submit("upload-next", upload);
    fixture.control.height = 101;
    assert.equal(await fixture.transactions.reconcile(false), "expired");
    assert.equal(fixture.state.minimumContextSlot, "300");
  } finally {
    await fixture.dispose();
  }
});

test("finalized failure remains journaled and cannot authorize a replacement", async () => {
  const fixture = await recoveryFixture();
  try {
    await fixture.transactions.submit("upload", upload);
    fixture.control.status = {
      slot: 1,
      confirmations: null,
      err: { InstructionError: [2, { Custom: 6008 }] },
      confirmationStatus: "finalized",
    };
    await assert.rejects(fixture.transactions.reconcile(), /6008/);
    assert.ok(fixture.state.pending);
    assert.match(fixture.state.failure!, /6008/);
    assert.deepEqual(fixture.state.completedActions, []);
    assert.equal(fixture.signCalls(), 1);
  } finally {
    await fixture.dispose();
  }
});

test("a finalized stale epoch prefix failure retires its wire for a reread; other finalized failures stay terminal", async () => {
  const fixture = await recoveryFixture();
  const rereads = (wire: string, rpcError: unknown) => refusalReactionV1(landedRefusalV1(wire, rpcError), "landed") === "reread";
  const discriminator = (name: string) => Uint8Array.from(idl.instructions.find((entry) => entry.name === name)!.discriminator);
  const action: Instruction = { programAddress: PROGRAM, accounts: [], data: new Uint8Array([9]) };
  try {
    for (const prefix of ["check_epoch_advance", "advance_epoch"]) {
      fixture.control.status = null;
      fixture.state.minimumContextSlot = "200";
      await fixture.transactions.submitInstructions("advance:0",
        [{ programAddress: PROGRAM, accounts: [], data: discriminator(prefix) }, action]);
      const wire = fixture.state.pending!.wireBase64;
      for (const [rpcError, expected] of [
        [{ InstructionError: [2, { Custom: 6017 }] }, true],
        [{ InstructionError: [2n, { Custom: 6007n }] }, true],
        [{ InstructionError: [3, { Custom: 6007 }] }, false],
        [{ InstructionError: [1, { Custom: 6017 }] }, false],
        [{ InstructionError: [2, { Custom: 6008 }] }, false],
        [{ InstructionError: [2, "InvalidAccountData"] }, false],
        ["InstructionError(2, Custom(6017))", false],
      ] as const)
        assert.equal(rereads(wire, rpcError), expected, JSON.stringify(rpcError, (_, v: unknown) =>
          typeof v === "bigint" ? v.toString() : v));
      const sent = fixture.control.sent.length;
      fixture.control.status = { slot: 250, confirmations: null,
        err: { InstructionError: [2, { Custom: prefix === "advance_epoch" ? 6007 : 6017 }] }, confirmationStatus: "finalized" };
      assert.equal(await fixture.transactions.reconcile(), "expired");
      const saved = await fixture.store.load(fixture.state.binding);
      for (const state of [fixture.state, saved]) {
        assert.equal(state.pending, undefined);
        assert.equal(state.failure, undefined);
        assert.equal(state.minimumContextSlot, "250");
        assert.deepEqual(state.completedActions, []);
      }
      assert.equal(fixture.control.sent.length, sent, "a failed signature is never rebroadcast");
    }
    // The same codes from another program, or from the action itself, stay terminal.
    fixture.control.status = null;
    await fixture.transactions.submitInstructions("advance:0", [{ ...upload, data: discriminator("check_epoch_advance") }, action]);
    assert.equal(rereads(fixture.state.pending!.wireBase64, { InstructionError: [2, { Custom: 6017 }] }), false);
    fixture.control.status = { slot: 260, confirmations: null,
      err: { InstructionError: [3, { Custom: 6007 }] }, confirmationStatus: "finalized" };
    await assert.rejects(fixture.transactions.reconcile(), /6007/);
    assert.ok(fixture.state.pending);
    assert.match(fixture.state.failure!, /6007/);
    assert.deepEqual(fixture.state.completedActions, []);
  } finally {
    await fixture.dispose();
  }
});

test("a simulated refusal names its instruction and error, and the reaction, wherever the prefix sits", async () => {
  const fixture = await recoveryFixture();
  const check: Instruction = { programAddress: PROGRAM, accounts: [],
    data: Uint8Array.from(idl.instructions.find((entry) => entry.name === "check_epoch_advance")!.discriminator) };
  const consent: Instruction = { programAddress: address("Ed25519SigVerify111111111111111111111111111"), accounts: [],
    data: new Uint8Array([1]) };
  try {
    for (const [instructions, index] of [[[check, upload], 2], [[consent, check, upload], 3]] as const) {
      for (const failure of [{ InstructionError: [index, { Custom: 6017 }] }, { InstructionError: [BigInt(index), { Custom: 6017n }] }]) {
        fixture.control.simulationError = failure;
        const refused = await fixture.transactions.submitInstructions("commit", instructions).then(
          () => assert.fail("simulation refusal must throw"), (thrown: unknown) => thrown);
        assert.ok(refused instanceof SimulationRefused);
        assert.deepEqual(refused.refusal, { index, instruction: "check_epoch_advance", error: "EpochAdvanceRequired" });
        assert.equal(refused.reaction, "advance");
      }
      // The same code against the action (the system program here) stands.
      fixture.control.simulationError = { InstructionError: [index + 1, { Custom: 6017 }] };
      const refused = await fixture.transactions.submitInstructions("commit", instructions).catch((thrown: unknown) => thrown);
      assert.ok(refused instanceof SimulationRefused);
      assert.equal(refused.reaction, "keep");
    }
    assert.equal(fixture.signCalls(), 0, "no refused simulation is signed");
    assert.equal(fixture.state.pending, undefined);
  } finally {
    await fixture.dispose();
  }
});


test("a proof step runs at the IDL's compute envelope; a measured step above it is refused unsigned", async () => {
  const fixture = await recoveryFixture();
  /** The SetComputeUnitLimit of a sent wire. */
  const limitOf = (wire: string) => {
    const message = getCompiledTransactionMessageDecoder().decode(getTransactionDecoder().decode(Buffer.from(wire, "base64")).messageBytes);
    if (message.version !== 0) throw new Error("version 0 messages only");
    const data = message.instructions[0]!.data!;
    assert.equal(data[0], 2);
    return new DataView(data.buffer, data.byteOffset, data.byteLength).getUint32(1, true);
  };
  try {
    await fixture.transactions.submitInstructions("commit", [upload]);
    assert.equal(limitOf(fixture.control.sent.at(-1)!), 1100, "other transactions: the measured units and 10%");
    assert.equal(fixture.state.pending?.computeUnitLimit, 1100);
    assert.equal(fixture.state.computeUnitLimits?.commit, 1100);
    fixture.state.pending = undefined;
    fixture.control.unitsConsumed = 1_257_000;
    await fixture.transactions.submitInstructions("advance:0", [upload], { computeUnitLimit: 1_300_000 });
    assert.equal(limitOf(fixture.control.sent.at(-1)!), 1_300_000, "a proof step: the step envelope");
    const saved = await fixture.store.load(fixture.state.binding);
    assert.equal(saved.pending?.computeUnitLimit, 1_300_000);
    assert.equal(fixture.state.computeUnitLimits?.["advance:0"], 1_300_000);
    fixture.state.pending = undefined;
    fixture.control.unitsConsumed = 1_300_001;
    const signs = fixture.signCalls();
    await assert.rejects(fixture.transactions.submitInstructions("advance:1", [upload], { computeUnitLimit: 1_300_000 }),
      /compute envelope/);
    assert.equal(fixture.signCalls(), signs);
  } finally {
    await fixture.dispose();
  }
});

test("an ordered multi-instruction claim bundle is simulated unsigned and journaled as one signed wire", async () => {
  const fixture = await recoveryFixture();
  try {
    const ata = { ...upload, data: new Uint8Array([1]) };
    const claim = { ...upload, data: new Uint8Array([2]) };
    assert.equal(await fixture.transactions.submitInstructions("atomic-claim", [ata, claim]), "pending");
    const wire = fixture.state.pending!.wireBase64;
    const transaction = getTransactionDecoder().decode(Buffer.from(wire, "base64"));
    const message = getCompiledTransactionMessageDecoder().decode(transaction.messageBytes);
    assert.ok(message.version === 0);
    assert.deepEqual(Array.from(message.instructions[2].data ?? []), [1]);
    assert.deepEqual(Array.from(message.instructions[3].data ?? []), [2]);
    assert.equal(message.instructions.length, 4);
    assert.equal(fixture.signCalls(), 1);
    assert.equal(fixture.control.probes[0].sigVerify, false);
    assert.deepEqual(fixture.control.sent, [wire]);
    assert.equal((await fixture.store.load(fixture.state.binding)).pending?.wireBase64, wire);
  } finally { await fixture.dispose(); }
});


// SOURCE ONLY: optional epoch budget controls, not an SVM fee/rent measurement.
test("unknown/capped exact fees and insufficient reserve refuse before signer/send", async () => {
  const budget = { maximumFeeLamports: 5001n, additionalDebitLamports: 20n, reserveLamports: 30n };
  for (const branch of ["unknown", "cap", "balance"]) {
    const fixture = await recoveryFixture(budget);
    try {
      if (branch === "unknown") fixture.control.feeQuote = null;
      if (branch === "cap") fixture.control.feeQuote = 5002;
      if (branch === "balance") fixture.control.balance = 5050;
      await assert.rejects(fixture.transactions.submit("epoch-start:1", upload),
        branch === "unknown" ? /unavailable/ : branch === "cap" ? /cap/ : /reserve/);
      assert.equal(fixture.signCalls(), 0);
      assert.equal(fixture.control.sent.length, 0);
      assert.equal(fixture.state.pending, undefined);
    } finally { await fixture.dispose(); }
  }
});
test("a fee cap breach and missing funds refuse with stable reasons; an unavailable quote stays retryable", async () => {
  const budget = { maximumFeeLamports: 5001n, additionalDebitLamports: 20n, reserveLamports: 30n };
  for (const [branch, reason] of [["cap", "fee_cap_exceeded"], ["balance", "insufficient_funds"], ["unknown", undefined]] as const) {
    const fixture = await recoveryFixture(budget);
    try {
      if (branch === "unknown") fixture.control.feeQuote = null;
      if (branch === "cap") fixture.control.feeQuote = 5002;
      if (branch === "balance") fixture.control.balance = 5050;
      const thrown = await fixture.transactions.submit("epoch-start:1", upload).then(() => undefined, (error: unknown) => error);
      assert.ok(thrown instanceof Error);
      assert.equal(thrown instanceof NativeBudgetRefusal ? thrown.reason : undefined, reason, branch);
    } finally { await fixture.dispose(); }
  }
});
test("the journal adds the exact quoted fee of every landed budgeted transaction, failed or not", async () => {
  const fixture = await recoveryFixture({ maximumFeeLamports: 5001n, additionalDebitLamports: 0n, reserveLamports: 0n });
  const check: Instruction = { programAddress: PROGRAM, accounts: [],
    data: Uint8Array.from(idl.instructions.find((entry) => entry.name === "check_epoch_advance")!.discriminator) };
  try {
    assert.equal(fixture.state.feeLamports, undefined);
    await fixture.transactions.submit("commit", upload);
    fixture.control.status = { slot: 250, confirmations: null, err: null, confirmationStatus: "finalized" };
    assert.equal(await fixture.transactions.reconcile(), "finalized");
    assert.equal(fixture.state.feeLamports, "5001");
    // A landed transaction whose program failed (here its stale epoch prefix) still paid its fee.
    fixture.control.status = null;
    fixture.control.slot = 300;
    fixture.control.feeQuote = 5000;
    await fixture.transactions.submitInstructions("advance:0", [check, upload]);
    fixture.control.status = { slot: 310, confirmations: null, err: { InstructionError: [2, { Custom: 6017 }] },
      confirmationStatus: "finalized" };
    assert.equal(await fixture.transactions.reconcile(), "expired");
    assert.equal(fixture.state.feeLamports, "10001");
    // It is counted as a landed failed transaction, beside the completed actions.
    assert.deepEqual(fixture.state.completedActions, ["commit"]);
    assert.deepEqual(fixture.state.failedActions, ["advance:0"]);
    // A signature that expired unlanded paid nothing.
    fixture.control.status = null;
    fixture.control.slot = 400;
    await fixture.transactions.submit("advance:0", upload);
    fixture.control.height = 101;
    assert.equal(await fixture.transactions.reconcile(), "expired");
    const saved = await fixture.store.load(fixture.state.binding);
    assert.equal(saved.feeLamports, "10001");
    assert.deepEqual(saved.failedActions, ["advance:0"]);
  } finally { await fixture.dispose(); }
});
test("exact final message quote covers fee+rental reserve and is rechecked for same-wire resend", async () => {
  const fixture = await recoveryFixture({ maximumFeeLamports: 5001n, additionalDebitLamports: 20n, reserveLamports: 30n });
  try {
    fixture.control.balance = 5051;
    await fixture.transactions.submit("epoch-start:1", upload);
    const pending = { ...fixture.state.pending! };
    const actual = getTransactionDecoder().decode(Buffer.from(pending.wireBase64, "base64"));
    assert.equal(fixture.control.quotedMessages[0], Buffer.from(actual.messageBytes).toString("base64"));
    assert.equal(fixture.signCalls(), 1);
    fixture.control.balance = 5050;
    await assert.rejects(fixture.transactions.reconcile(), /reserve/);
    assert.deepEqual(fixture.state.pending, pending);
    assert.equal(fixture.control.sent.length, 1);
    fixture.control.balance = 5051;
    await fixture.transactions.reconcile();
    assert.equal(fixture.control.sent[1], fixture.control.sent[0]);
    assert.equal(fixture.signCalls(), 1);
    const quotes = fixture.control.quotedMessages.length;
    fixture.control.balance = 0;
    fixture.control.status = { slot: 250, confirmations: null, err: null, confirmationStatus: "finalized" };
    assert.equal(await fixture.transactions.reconcile(), "finalized");
    assert.equal(fixture.control.quotedMessages.length, quotes, "known finalized action needs no new fee authorization");
  } finally { await fixture.dispose(); }
});


// SOURCE ONLY: real cached signer-interface controls; no execution claim.
test("budgeted helper refuses modifying and dual signers before any method or journal", async () => {
  const original = await generateKeyPairSigner();
  let signerCalls = 0, rpcCalls = 0, saves = 0;
  const modifying: TransactionModifyingSigner = { address: original.address,
    modifyAndSignTransactions: async () => { signerCalls += 1; throw new Error("refused modifying signer must not run"); } };
  const rpc = createSolanaRpcFromTransport(async () => { rpcCalls += 1; throw new Error("unexpected RPC"); });
  const state: JourneyCheckpoint = { version: 1, binding: "signer-interface", completedActions: [] };
  const store = { save: async () => { saves += 1; } };
  const budget = { maximumFeeLamports: 5001n, additionalDebitLamports: 0n, reserveLamports: 0n };
  for (const signer of [modifying, { ...original, ...modifying }]) {
    assert.throws(() => new DurableTransactions(rpc, signer, store, state, 0n, budget), /immutable partial signer/);
    assert.doesNotThrow(() => new DurableTransactions(rpc, signer, store, state, 0n), "legacy unbudgeted support is unchanged");
  }
  assert.equal(signerCalls, 0); assert.equal(rpcCalls, 0); assert.equal(saves, 0);
  assert.equal(state.pending, undefined);
});
test("budgeted partial signer cannot journal a mutated message buffer", async () => {
  const fixture = await recoveryFixture({ maximumFeeLamports: 5001n, additionalDebitLamports: 0n, reserveLamports: 0n },
    (original) => ({ ...original, signTransactions: async (transactions, config) => {
      // Deliberately violate the partial-signing interface to exercise the final
      // private byte-copy check, rather than using a conforming modifying wallet.
      const bytes = transactions[0].messageBytes;
      assert.equal(Reflect.set(bytes, bytes.length - 1, bytes[bytes.length - 1] ^ 1), true);
      return original.signTransactions(transactions, config);
    } }));
  try {
    await assert.rejects(fixture.transactions.submit("epoch-start:1", upload), /immutable budget approval/);
    assert.equal(fixture.signCalls(), 1);
    assert.equal(fixture.control.sent.length, 0);
    assert.equal(fixture.state.pending, undefined);
    assert.equal((await fixture.store.load(fixture.state.binding)).pending, undefined);
  } finally { await fixture.dispose(); }
});

test("a start or seed that lost a race to another miner retires its wire for a reread; other failures stay terminal", async () => {
  // Two miners start (or seed) the same epoch at once: the one that lands second fails with the
  // system program's AccountAlreadyInUse (0) from the epoch account's creation, or with the
  // program's WrongDomain, WrongWindow or SeedUnavailable once the epoch moved on. The chain
  // state it would have made exists, so the caller rereads it instead of halting.
  const fixture = await recoveryFixture();
  const rereads = (wire: string, rpcError: unknown) => refusalReactionV1(landedRefusalV1(wire, rpcError), "landed") === "reread";
  const discriminator = (name: string) => Uint8Array.from(idl.instructions.find((entry) => entry.name === name)!.discriminator);
  try {
    for (const [name, codes] of [["start_epoch", [0, 6007, 6008]], ["fix_seed", [6007, 6008, 6009]]] as const) {
      fixture.control.status = null;
      fixture.state.minimumContextSlot = "200";
      await fixture.transactions.submitInstructions(`${name === "start_epoch" ? "epoch-start" : "epoch-seed"}:1`,
        [{ programAddress: PROGRAM, accounts: [], data: discriminator(name) }]);
      const wire = fixture.state.pending!.wireBase64;
      // The compute budget takes the first two instructions; the epoch step is the third.
      for (const code of codes) assert.equal(rereads(wire, { InstructionError: [2, { Custom: code }] }), true);
      for (const [rpcError, expected] of [
        [{ InstructionError: [2n, { Custom: 6007n }] }, true],
        [{ InstructionError: [1, { Custom: 6007 }] }, false],
        [{ InstructionError: [2, { Custom: 6010 }] }, false],
        [{ InstructionError: [2, { Custom: name === "fix_seed" ? 0 : 6009 }] }, false],
        [{ InstructionError: [2, "InvalidAccountData"] }, false],
      ] as const)
        assert.equal(rereads(wire, rpcError), expected, JSON.stringify(rpcError, (_, v: unknown) =>
          typeof v === "bigint" ? v.toString() : v));
      const sent = fixture.control.sent.length;
      fixture.control.status = { slot: 250, confirmations: null, err: { InstructionError: [2, { Custom: codes[0] }] },
        confirmationStatus: "finalized" };
      assert.equal(await fixture.transactions.reconcile(), "expired");
      const saved = await fixture.store.load(fixture.state.binding);
      for (const state of [fixture.state, saved]) {
        assert.equal(state.pending, undefined);
        assert.equal(state.failure, undefined);
        assert.equal(state.minimumContextSlot, "250");
      }
      assert.ok(fixture.state.failedActions?.includes(`${name === "start_epoch" ? "epoch-start" : "epoch-seed"}:1`),
        "the landed failure paid its fee and is counted");
      assert.equal(fixture.control.sent.length, sent, "a failed signature is never rebroadcast");
    }
    // The same codes from another program's instruction stay terminal.
    fixture.control.status = null;
    await fixture.transactions.submitInstructions("epoch-start:2", [{ ...upload, data: discriminator("start_epoch") }]);
    assert.equal(rereads(fixture.state.pending!.wireBase64, { InstructionError: [2, { Custom: 0 }] }), false);
  } finally {
    await fixture.dispose();
  }
});

test("a simulated lost race counts only when the confirmed chain shows the other miner's step", () => {
  // The same codes come from wrong accounts too; that must stay a visible error, not a quiet wait.
  for (const [step, confirmed, expected] of [
    [{ starting: true, number: 5n }, { latestEpoch: 5n }, true],
    [{ starting: true, number: 5n }, { latestEpoch: 6n }, true],
    [{ starting: true, number: 5n }, { latestEpoch: 4n }, false],
    [{ starting: false, number: 5n }, { latestEpoch: 5n, seeded: true }, true],
    [{ starting: false, number: 5n }, { latestEpoch: 6n, seeded: false }, true],
    [{ starting: false, number: 5n }, { latestEpoch: 5n, seeded: false }, false],
  ] as const) assert.equal(epochRaceWonByAnotherV1(step, confirmed), expected, JSON.stringify({ ...step, ...confirmed },
    (_, v: unknown) => typeof v === "bigint" ? v.toString() : v));
});

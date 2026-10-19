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
  SimulationRefused,
  type NativeSubmissionBudget,
} from "../client/transactions.js";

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
    height: 99,
    slot: 200,
    simulationError: null as unknown,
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
            unitsConsumed: 1000,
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
        result = { context: { slot: 1 }, value: [control.status] };
        break;
      case "getBlockHeight":
        result = control.height;
        break;
      case "getEpochInfo":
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

test("prefix retry classifies only the exact instruction/custom code including Kit bigint RPC decoding", () => {
  for (const [index, code] of [
    [2, 6017],
    [2n, 6017n],
  ]) {
    assert.equal(
      new SimulationRefused(
        "advance",
        { InstructionError: [index, { Custom: code }] },
        [],
      ).instructionCustomError(2, 6017),
      true,
    );
  }
  for (const rpcError of [
    { InstructionError: [3, { Custom: 6017 }] },
    { InstructionError: [2, { Custom: 6008 }] },
    "InstructionError(2, Custom(6017))",
    { InstructionError: ["2", { Custom: "6017" }] },
  ]) {
    assert.equal(
      new SimulationRefused("advance", rpcError, []).instructionCustomError(
        2,
        6017,
      ),
      false,
    );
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

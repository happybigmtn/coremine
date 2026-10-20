// Refusals by name: the failing instruction's IDL name and the error's name, from the exact
// instruction list a transaction compiled, and the reaction each refusal gets.
import test from "node:test";
import assert from "node:assert/strict";
import { address, appendTransactionMessageInstructions, compileTransaction, createTransactionMessage,
  generateKeyPairSigner, getBase64EncodedWireTransaction, setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash, signTransactionMessageWithSigners, type Instruction } from "@solana/kit";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import idl from "../idl/coremine.json" with { type: "json" };
import { PROGRAM } from "../client/native-client.js";
import { landedRefusalV1, nativeRefusalV1, refusalReactionV1 } from "../client/refusals.js";

const named = (name: string): Instruction => ({ programAddress: PROGRAM, accounts: [],
  data: Uint8Array.from(idl.instructions.find((entry) => entry.name === name)!.discriminator) });
const budget = [getSetComputeUnitLimitInstruction({ units: 1 }), getSetComputeUnitPriceInstruction({ microLamports: 0 })];
const ED25519 = address("Ed25519SigVerify111111111111111111111111111");
const other: Instruction = { programAddress: ED25519, accounts: [], data: new Uint8Array([1]) };

test("a refusal is named by the failing instruction and its error, wherever the instruction sits", () => {
  // The prefix check is third after the compute budget, or fourth after a consent instruction:
  // its name, not its position, identifies it.
  for (const instructions of [[...budget, named("check_epoch_advance"), named("record_commitment")],
    [...budget, other, named("check_epoch_advance"), named("record_commitment")]]) {
    const index = instructions.findIndex((item) => item.data?.[0] === named("check_epoch_advance").data![0]);
    assert.deepEqual(nativeRefusalV1(instructions, { InstructionError: [index, { Custom: 6017 }] }),
      { index, instruction: "check_epoch_advance", error: "EpochAdvanceRequired" });
    // Kit's RPC decoding gives bigints.
    assert.deepEqual(nativeRefusalV1(instructions, { InstructionError: [BigInt(index), { Custom: 6007n }] }),
      { index, instruction: "check_epoch_advance", error: "WrongDomain" });
  }
  const start = [...budget, named("start_epoch")];
  assert.deepEqual(nativeRefusalV1(start, { InstructionError: [2, { Custom: 0 }] }),
    { index: 2, instruction: "start_epoch", error: "AccountAlreadyInUse" });
  assert.deepEqual(nativeRefusalV1(start, { InstructionError: [2, "InvalidAccountData"] }),
    { index: 2, instruction: "start_epoch", error: "InvalidAccountData" });
  assert.deepEqual(nativeRefusalV1(start, { InstructionError: [1, { Custom: 6017 }] }),
    { index: 1, instruction: "ComputeBudget", error: "Custom(6017)" }, "another program's codes are not the Mine's errors");
  assert.deepEqual(nativeRefusalV1([...budget, other], { InstructionError: [2, { Custom: 6017 }] }),
    { index: 2, instruction: ED25519, error: "Custom(6017)" });
  for (const rpcError of ["InstructionError(2, Custom(6017))", { InstructionError: ["2", { Custom: "6017" }] }, null,
    "BlockhashNotFound"])
    assert.equal(nativeRefusalV1(start, rpcError), undefined);
});

test("a landed refusal is named from the signed wire's own instructions", async () => {
  const signer = await generateKeyPairSigner();
  const message = appendTransactionMessageInstructions([...budget, other, named("advance_epoch"), named("admit_native_proof")],
    setTransactionMessageLifetimeUsingBlockhash({ blockhash: "11111111111111111111111111111112" as never,
      lastValidBlockHeight: 1n }, setTransactionMessageFeePayerSigner(signer, createTransactionMessage({ version: 0 }))));
  assert.ok(compileTransaction(message));
  const wire = getBase64EncodedWireTransaction(await signTransactionMessageWithSigners(message));
  assert.deepEqual(landedRefusalV1(wire, { InstructionError: [3, { Custom: 6007 }] }),
    { index: 3, instruction: "advance_epoch", error: "WrongDomain" });
  assert.deepEqual(landedRefusalV1(wire, { InstructionError: [4, { Custom: 6007 }] }),
    { index: 4, instruction: "admit_native_proof", error: "WrongDomain" });
});

test("the reaction to each refusal: a lost race or stale prefix is reread or advanced; the rest stands", () => {
  const refusal = (instruction: string, error: string) => ({ index: 2, instruction, error });
  for (const [instruction, error, simulated, landed] of [
    ["check_epoch_advance", "EpochAdvanceRequired", "advance", "reread"],
    ["check_epoch_advance", "WrongDomain", "keep", "reread"],
    ["advance_epoch", "WrongDomain", "keep", "reread"],
    ["advance_epoch", "EpochAdvanceRequired", "keep", "reread"],
    ["advance_epoch", "WrongWindow", "keep", "keep"],
    ["start_epoch", "AccountAlreadyInUse", "lost-race", "reread"],
    ["start_epoch", "WrongDomain", "lost-race", "reread"],
    ["start_epoch", "WrongWindow", "lost-race", "reread"],
    ["start_epoch", "SeedUnavailable", "keep", "keep"],
    ["start_epoch", "IntegerOverflow", "keep", "keep"],
    ["fix_seed", "SeedUnavailable", "wait-starting-hash", "reread"],
    ["fix_seed", "WrongDomain", "lost-race", "reread"],
    ["fix_seed", "WrongWindow", "lost-race", "reread"],
    ["fix_seed", "AccountAlreadyInUse", "keep", "keep"],
    ["record_commitment", "EpochAdvanceRequired", "keep", "keep"],
    ["admit_native_proof", "WrongDomain", "keep", "keep"],
    [ED25519, "Custom(6017)", "keep", "keep"],
  ] as const) {
    assert.equal(refusalReactionV1(refusal(instruction, error), "simulated"), simulated, `${instruction} ${error} simulated`);
    assert.equal(refusalReactionV1(refusal(instruction, error), "landed"), landed, `${instruction} ${error} landed`);
  }
  assert.equal(refusalReactionV1(undefined, "landed"), "keep");
});

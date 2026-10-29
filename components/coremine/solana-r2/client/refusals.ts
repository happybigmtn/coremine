// Refusals of mining transactions, by name. A transaction that fails (in simulation or after
// it landed) names its failing top-level instruction by index and a custom error by number.
// This module turns that into the instruction's IDL name and the error's IDL name, from the
// exact instruction list the transaction compiled, and owns the reaction to each refusal: a
// lost race or a stale epoch prefix is reread or advanced past; everything else stands.
import {
  address,
  getBase64Encoder,
  getCompiledTransactionMessageDecoder,
  getTransactionDecoder,
  type Address,
  type ReadonlyUint8Array,
} from "@solana/kit";
import idl from "../idl/coremine.json" with { type: "json" };

const PROGRAM = address(idl.address);
const COMPUTE_BUDGET = address("ComputeBudget111111111111111111111111111111");
/** System program errors a mining instruction passes on from its account-creating CPI:
 * AccountAlreadyInUse when the account exists (start_epoch creating the epoch account another
 * miner created). Only mining-program instructions are named this way. */
const SYSTEM_ERRORS: Readonly<Record<number, string>> = { 0: "AccountAlreadyInUse" };

/** An instruction as compiled: its program and data. */
export interface CompiledInstructionV1 { programAddress: Address; data?: ReadonlyUint8Array }
/** A refusal by name: `instruction` is the mining program's IDL instruction name, or
 * `ComputeBudget` / the program address for another program's; `error` is the mining program's
 * IDL error name, a system error name, `Custom(n)`, or the runtime's instruction error. */
export interface NativeRefusalV1 { index: number; instruction: string; error: string }

/** The mining program's IDL name of an instruction, or undefined for another program's or
 * unknown data. */
export function miningInstructionNameV1(programAddress: Address, data: ReadonlyUint8Array | undefined): string | undefined {
  if (programAddress !== PROGRAM || !data) return undefined;
  return idl.instructions.find((entry) => data.length >= entry.discriminator.length
    && entry.discriminator.every((value, index) => data[index] === value))?.name;
}
const instructionName = (instruction: CompiledInstructionV1 | undefined) => !instruction ? "unknown"
  : instruction.programAddress === COMPUTE_BUDGET ? "ComputeBudget"
    : miningInstructionNameV1(instruction.programAddress, instruction.data) ?? instruction.programAddress;

/** Names the refusal `rpcError` reports against the compiled `instructions` (compute budget
 * included, in message order). Undefined when the error names no instruction. */
export function nativeRefusalV1(instructions: ReadonlyArray<CompiledInstructionV1>, rpcError: unknown): NativeRefusalV1 | undefined {
  if (!rpcError || typeof rpcError !== "object" || !("InstructionError" in rpcError)) return undefined;
  const failure = rpcError.InstructionError;
  if (!Array.isArray(failure) || failure.length !== 2 || (typeof failure[0] !== "number" && typeof failure[0] !== "bigint"))
    return undefined;
  const index = Number(failure[0]);
  if (!Number.isSafeInteger(index) || index < 0) return undefined;
  const instruction = instructions[index];
  const detail: unknown = failure[1];
  let error: string;
  if (detail !== null && typeof detail === "object" && "Custom" in detail
    && (typeof detail.Custom === "number" || typeof detail.Custom === "bigint")) {
    const code = Number(detail.Custom);
    if (!Number.isSafeInteger(code)) return undefined;
    const mining = instruction?.programAddress === PROGRAM;
    error = (mining ? idl.errors.find((entry) => entry.code === code)?.name ?? SYSTEM_ERRORS[code] : undefined) ?? `Custom(${code})`;
  } else if (typeof detail === "string") error = detail;
  else return undefined;
  return { index, instruction: instructionName(instruction), error };
}

/** Names a landed transaction's refusal from its signed wire (a version 0 message without
 * lookup tables, as mining transactions are compiled). */
export function landedRefusalV1(wireBase64: string, rpcError: unknown): NativeRefusalV1 | undefined {
  let message;
  // A wire this module cannot decode names nothing, so its refusal stands.
  try {
    message = getCompiledTransactionMessageDecoder().decode(
      getTransactionDecoder().decode(getBase64Encoder().encode(wireBase64)).messageBytes);
  } catch { return undefined; }
  if (message.version !== 0 || ("addressTableLookups" in message && (message.addressTableLookups?.length ?? 0) > 0))
    return undefined;
  return nativeRefusalV1(message.instructions.map((item) => ({
    programAddress: message.staticAccounts[item.programAddressIndex]!, data: item.data })), rpcError);
}

/** What the caller does about a refusal:
 * - `reread`: the chain moved past what the transaction was built for (another miner's start,
 *   seed or advance, a deadline); its state is reread and the step built again;
 * - `advance`: the prefix check found the latest epoch over; the same action is rebuilt with
 *   advance_epoch in place of check_epoch_advance;
 * - `wait-starting-hash`: the seed's starting block hash is not yet available;
 * - `lost-race`: a start or seed refused in simulation with a code another miner's landed step
 *   gives (wrong accounts give it too): reread at confirmed, and only if the chain shows that
 *   step treat it as lost;
 * - `keep`: the refusal stands. */
export type NativeRefusalReactionV1 = "reread" | "advance" | "wait-starting-hash" | "lost-race" | "keep";

const PREFIXES = ["check_epoch_advance", "advance_epoch"];
/** The epoch moved on (or the latest epoch is over) under a prefix built for an older one. */
const STALE_PREFIX = ["WrongDomain", "EpochAdvanceRequired"];
/** Epoch start and seed transactions race every other miner of the currency. When two are sent
 * at once, the second fails because the first already made the state it would have made: its
 * epoch account exists (start_epoch: AccountAlreadyInUse), or the epoch moved on (WrongDomain,
 * WrongWindow, or SeedUnavailable for fix_seed). */
const LOST_RACES: Readonly<Record<string, ReadonlyArray<string>>> = {
  start_epoch: ["AccountAlreadyInUse", "WrongDomain", "WrongWindow"],
  fix_seed: ["WrongDomain", "WrongWindow", "SeedUnavailable"],
};

// The reaction table names IDL instructions and errors: an IDL that renames one must fail here,
// not silently stop matching.
for (const name of [...PREFIXES, ...Object.keys(LOST_RACES), "fix_seed"])
  if (!idl.instructions.some((entry) => entry.name === name)) throw new Error(`The IDL has no ${name} instruction`);
for (const name of [...STALE_PREFIX, ...Object.values(LOST_RACES).flat(), "SeedUnavailable"])
  if (!idl.errors.some((entry) => entry.name === name) && !Object.values(SYSTEM_ERRORS).includes(name))
    throw new Error(`The IDL has no ${name} error`);

/** The reaction to a refusal, in simulation (nothing signed) or landed (fee paid, signature
 * spent). */
export function refusalReactionV1(refusal: NativeRefusalV1 | undefined, stage: "simulated" | "landed"): NativeRefusalReactionV1 {
  if (!refusal) return "keep";
  const { instruction, error } = refusal;
  if (stage === "landed") {
    if (PREFIXES.includes(instruction) && STALE_PREFIX.includes(error)) return "reread";
    return LOST_RACES[instruction]?.includes(error) ? "reread" : "keep";
  }
  if (instruction === "check_epoch_advance" && error === "EpochAdvanceRequired") return "advance";
  if (instruction === "fix_seed" && error === "SeedUnavailable") return "wait-starting-hash";
  return LOST_RACES[instruction]?.includes(error) ? "lost-race" : "keep";
}

/** A simulated lost race counts only when the chain, read at confirmed, shows the other miner's
 * step: the epoch exists (start), or it was seeded or superseded (seed). */
export function epochRaceWonByAnotherV1(step: { starting: boolean; number: bigint },
  confirmed: { latestEpoch: bigint; seeded?: boolean }): boolean {
  return step.starting ? confirmed.latestEpoch >= step.number
    : confirmed.latestEpoch > step.number || confirmed.seeded === true;
}

import { airdropMinorUnitsV3 } from "./airdrop-v3.js";
import { copyNativeAggregatePlanV1, nativeAggregateBindingV1, prepareNativeAggregateV1, type NativeAggregatePlanV1 } from "./aggregate-v1.js";
import { deriveNativeRootV1, deriveNativeRootPathV1, nativeRootPathBindingV1, buildNativeRootPathWritesV1 } from "./root-v1.js";
import { buildNativeTipConsentV1 } from "./tip-v1.js";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { lstat } from "node:fs/promises";
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import {
  address,
  assertIsSignatureBytes,
  getPublicKeyFromAddress,
  verifySignature,
  isOffCurveAddress,
  createSignableMessage,
  isMessagePartialSigner,
  getAddressEncoder,
  getAddressDecoder,
  getU32Decoder,
  getU8Decoder,
  isSome,
  getBase58Decoder,
  getBase58Encoder,
  getProgramDerivedAddress,
  getU64Encoder,
  getU64Decoder,
  getBase64Encoder,
  getCompiledTransactionMessageDecoder,
  getTransactionDecoder,
  getArrayDecoder,
  getStructDecoder,
  getBlockhashDecoder,
  type Address,
  type Instruction,
  type TransactionSigner,
  type TransactionPartialSigner,
} from "@solana/kit";
import { fetchSysvarClock } from "@solana/sysvars";
import { keccak_256 } from "@noble/hashes/sha3.js";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import {
  CheckpointStore,
  CheckpointFile,
  decodeCheckpoint,
  type JourneyCheckpoint,
  type JourneyLease,
} from "./checkpoint.js";
import {
  NativeMiner,
  textField,
  type MiningStatement,
  type FinalizedBoundary,
} from "./miner.js";
import { getCreateAssociatedTokenIdempotentInstruction, getMintDecoder, getMintSize, getTokenSize } from "@solana-program/token";
import { buildNativeTipAdmissionInstructionsV1, deriveNativeTipV1, nativeTipAuthorizationHashV1 } from "./tip-v1.js";
import { buildNativePdaRootTipHandoffV1, type NativePdaRootTipAccountsV1 } from "./pda-root-tip-v1.js";
import { buildNativePdaTipHandoffV1, deriveNativePdaTipConsentV1 } from "./pda-tip-v1.js";
import { deriveNativePdaWorkConsentV1, type NativePdaWorkerAuthorizationV1 } from "./pda-prework-v1.js";
import {
  DurableTransactions,
  NativeBudgetRefusal,
  assertNativeBudgetSigner,
  SimulationRefused,
  customInstructionFailure,
  type NativeRpc,
  type NativeSubmissionBudget,
} from "./transactions.js";

export const PROGRAM = address(idl.address);
// Independent token-side authority; must match the admitted gate executable.
export const TOKEN_GATE = address(gateIdl.address);
const INSTRUCTIONS = address("Sysvar1nstructions1111111111111111111111111");
const SLOT_HASHES = address("SysvarS1otHashes111111111111111111111111111");
const SYSTEM = address("11111111111111111111111111111111");
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const addrBytes = (a: Address) => new Uint8Array(getAddressEncoder().encode(a));
/** The mining-program instruction a finalized failure names: its IDL name and custom error
 * code. Undefined when the failing instruction is not this program's, or not a custom error. */
function failedMiningInstruction(wireBase64: string, rpcError: unknown): { name: string; code: number } | undefined {
  const failure = customInstructionFailure(rpcError);
  if (!failure) return undefined;
  const message = getCompiledTransactionMessageDecoder().decode(
    getTransactionDecoder().decode(getBase64Encoder().encode(wireBase64)).messageBytes);
  // Mining transactions are compiled as version 0 messages without lookup tables.
  const instruction = message.version === 0 ? message.instructions[failure.index] : undefined;
  if (!instruction?.data || message.staticAccounts[instruction.programAddressIndex] !== PROGRAM) return undefined;
  const data = instruction.data;
  const match = idl.instructions.find((entry) => data.length >= entry.discriminator.length
    && entry.discriminator.every((value, index) => data[index] === value));
  return match ? { name: match.name, code: failure.code } : undefined;
}
const errorCode = (name: string) => {
  const code = idl.errors.find((entry) => entry.name === name)?.code;
  if (code === undefined) throw new Error(`The IDL has no ${name} error`);
  return code;
};
const WRONG_DOMAIN = errorCode("WrongDomain");
const WRONG_WINDOW = errorCode("WrongWindow");
const SEED_UNAVAILABLE = errorCode("SeedUnavailable");
const EPOCH_ADVANCE_REQUIRED = errorCode("EpochAdvanceRequired");
/** Mining transactions carry a check/advance prefix built for one latest epoch.
 * Signed bytes may land after another caller or a deadline moved that boundary;
 * only this program's own prefix refusing for exactly that reason is retryable. */
export function isStaleEpochPrefixFailureV1(wireBase64: string, rpcError: unknown): boolean {
  const failed = failedMiningInstruction(wireBase64, rpcError);
  return failed !== undefined && ["check_epoch_advance", "advance_epoch"].includes(failed.name)
    && [WRONG_DOMAIN, EPOCH_ADVANCE_REQUIRED].includes(failed.code);
}
/** System program AccountAlreadyInUse, from creating an epoch account that already exists. */
const ACCOUNT_ALREADY_IN_USE = 0;
/** Epoch start and seed transactions race every other miner of the currency. When two are sent
 * at once, the second fails because the first already made the state it would have made: its
 * epoch account exists (start_epoch: AccountAlreadyInUse), or the epoch moved on (WrongDomain,
 * WrongWindow, or SeedUnavailable for fix_seed). The loser rereads the chain and continues. */
const LOST_EPOCH_RACES: Readonly<Record<string, ReadonlyArray<number>>> = {
  start_epoch: [ACCOUNT_ALREADY_IN_USE, WRONG_DOMAIN, WRONG_WINDOW],
  fix_seed: [WRONG_DOMAIN, WRONG_WINDOW, SEED_UNAVAILABLE],
};
export function isLostEpochRaceV1(instruction: string, code: number): boolean {
  return LOST_EPOCH_RACES[instruction]?.includes(code) ?? false;
}
/** A start or seed refused in simulation with a lost-race code (the same codes also come from
 * wrong accounts) counts as lost only when the chain, read at confirmed, shows the other miner's
 * step: the epoch exists (start), or it was seeded or superseded (seed). */
export function epochRaceWonByAnotherV1(step: { starting: boolean; number: bigint },
  confirmed: { latestEpoch: bigint; seeded?: boolean }): boolean {
  return step.starting ? confirmed.latestEpoch >= step.number
    : confirmed.latestEpoch > step.number || confirmed.seeded === true;
}
/** A start or seed that landed and failed because it lost the race (see isLostEpochRaceV1).
 * Only the step instruction itself failing for exactly those reasons is retryable. */
export function isLostEpochRaceFailureV1(wireBase64: string, rpcError: unknown): boolean {
  const failed = failedMiningInstruction(wireBase64, rpcError);
  return failed !== undefined && isLostEpochRaceV1(failed.name, failed.code);
}
const hex = (a: Uint8Array) => Buffer.from(a).toString("hex");
const raw = (a: string) =>
  new Uint8Array(Buffer.from(a.replace(/^0x/, ""), "hex"));
const concat = (...values: Array<Uint8Array>) =>
  new Uint8Array(Buffer.concat(values));
const utf8 = (a: string) => new TextEncoder().encode(a);
type Currency = IdlAccounts<Solana>["nativeCurrency"];
type Epoch = IdlAccounts<Solana>["nativeEpoch"];
/** Pure supplied-data comparison. This performs no RPC, filesystem or signer operation. */
export function validateNativeStartupDataV1(manifest: unknown, observations: unknown) {
  const result = { version: 1, family: "solana", ready_to_mine: false,
    runtime_admission: "pending", pending_checks: ["live_rpc_and_deployment_admission",
      "signer_possession_and_consent", "live_funds_fees_and_refundable_rent",
      "private_filesystem", "work_window_feasibility_and_worker_lifecycle"] };
  let code = "invalid_manifest";
  try {
    const record = (value: unknown, keys: string): Record<string, unknown> => {
      if (typeof value !== "object" || value === null || Array.isArray(value)
        || Object.keys(value).sort().join(" ") !== keys.split(" ").sort().join(" "))
        throw new Error("shape");
      if (Object.getPrototypeOf(value) !== Object.prototype) throw new Error("plain JSON object");
      return value as Record<string, unknown>;
    };
    const integer = (value: unknown): bigint => {
      if (typeof value !== "string" || value.length > 20) throw new Error("integer");
      return airdropMinorUnitsV3(value, 0);
    };
    const account = (value: unknown) => {
      if (typeof value !== "string") throw new Error("address");
      return address(value);
    };
    const hash = (value: unknown) => {
      if (typeof value !== "string" || !/^0x[0-9a-f]{64}$/.test(value)) throw new Error("hash");
    };
    const fields = "genesis miningProgram tokenGateProgram currency mint tokenProgram payer signer recipient miningProgramCodeSha256 tokenGateCodeSha256 decimals epochBudget squarings primalityRounds workWindow proofWindow";
    const offered = record(manifest, "version mode " + fields + " maximumTransactionFee maximumLifecycleFee");
    if (offered.version !== 1 || offered.mode !== "independent-native") throw new Error("version or mode");
    for (const key of ["genesis", "miningProgram", "tokenGateProgram", "currency", "mint", "tokenProgram", "payer", "signer", "recipient"])
      account(offered[key]);
    if (offered.miningProgram !== PROGRAM || offered.tokenGateProgram !== TOKEN_GATE) {
      code = "unsupported_client_programs";
      throw new Error("programs");
    }
    code = "invalid_manifest";
    if (offered.tokenProgram !== "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
      && offered.tokenProgram !== "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb") throw new Error("token program");
    if (offered.payer !== offered.signer || offered.currency === offered.mint || offered.recipient === SYSTEM)
      throw new Error("identity");
    hash(offered.miningProgramCodeSha256); hash(offered.tokenGateCodeSha256);
    if (typeof offered.decimals !== "number") throw new Error("decimals");
    airdropMinorUnitsV3(0n, offered.decimals);
    for (const key of ["epochBudget", "squarings", "workWindow", "proofWindow"])
      if (integer(offered[key]) === 0n) throw new Error("positive configuration");
    for (const key of ["squarings", "workWindow", "proofWindow"])
      if (integer(offered[key]) > (1n << 63n) - 1n) throw new Error("native signed64 domain");
    if (integer(offered.workWindow) + integer(offered.proofWindow) > (1n << 63n) - 1n)
      throw new Error("native deadline addition");
    if (integer(offered.primalityRounds) !== 64n) throw new Error("full primality");
    const txCap = integer(offered.maximumTransactionFee), totalCap = integer(offered.maximumLifecycleFee);
    if (txCap === 0n || txCap > totalCap) throw new Error("fee caps");
    code = "invalid_observations";
    const observed = record(observations, fields + " financials directory");
    for (const key of fields.split(" "))
      if (typeof observed[key] !== typeof offered[key] || observed[key] !== offered[key])
        throw new Error("binding");
    code = "invalid_financials";
    const financials = record(observed.financials, "balance refundableRent reserve transactionFee lifecycleFee");
    const balance = integer(financials.balance), rent = integer(financials.refundableRent);
    const reserve = integer(financials.reserve), txFee = integer(financials.transactionFee);
    const totalFee = integer(financials.lifecycleFee), needed = rent + reserve + totalFee;
    if (needed > (1n << 64n) - 1n || txFee === 0n || txFee > totalFee) throw new Error("financial bounds");
    code = "fee_cap_exceeded";
    if (txFee > txCap || totalFee > totalCap) throw new Error("cap");
    code = "insufficient_supplied_balance";
    if (balance < needed) throw new Error("balance");
    code = "unsafe_supplied_directory";
    const directory = record(observed.directory, "exists isDirectory absolute ownerMatches symlink mode");
    for (const key of ["exists", "isDirectory", "absolute", "ownerMatches"])
      if (directory[key] !== true) throw new Error("directory metadata");
    if (directory.symlink !== false || directory.mode !== 0o700) throw new Error("permissions");
  } catch {
    return { ...result, supplied_data: "refused", refusals: [code] };
  }
  const refusals: Array<string> = [];
  return { ...result, supplied_data: "consistent", refusals };
}

/** Pins come from a trusted deployment manifest, never from the RPC being admitted.
 * Hashes include the exact allocated account bytes (and padding), not a build template. */
export interface NativeExecutablePinV1 {
  owner: Address;
  accountSha256: string;
  codeSha256: string;
  programData?: { address: Address; accountSha256: string; upgradeAuthority: Address | null };
}
export interface NativeDeploymentAdmissionV1 {
  version: 1;
  genesis: string;
  currency: Address;
  mint: Address;
  tokenProgram: Address;
  decimals: number;
  immutableCurrencySha256: string;
  programs: { mining: NativeExecutablePinV1; gate: NativeExecutablePinV1;
    token: NativeExecutablePinV1; associated: NativeExecutablePinV1 };
}
const UPGRADEABLE_LOADER = address("BPFLoaderUpgradeab1e11111111111111111111111");
const LEGACY_LOADERS: Array<Address> = [address("BPFLoader1111111111111111111111111111111111"),
  address("BPFLoader2111111111111111111111111111111111")];
const CLASSIC_TOKEN = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const EXTENSIONS_TOKEN = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
/** Rounds of admission snapshots read before differing finalized slots are a disagreement. */
const ADMISSION_SNAPSHOT_ATTEMPTS = 10;
/** Program code accounts (ProgramData of an upgradeable program, the program account of a
 * legacy loader) are hundreds of KB. Once a full read has matched them to the pins, this
 * process reads them sliced to their first bytes and requires those bytes, the owner, the
 * executable flag and the size unchanged; the verified bytes stand in for the rest. Loader v3
 * changes code only by Upgrade, which rewrites ProgramData's deployment slot (and refuses a
 * second deployment in one slot), or by ExtendProgram, which changes the size; a legacy-loader
 * program cannot change. A full read is repeated at least every VERIFIED_CODE_MS, and at once
 * when a sliced read differs. */
const VERIFIED_CODE_MS = 10 * 60_000;
const CODE_SLICE_BYTES = 4096;
const verifiedCode = new Map<string, { at: number; accounts: Map<Address, NonNullable<AdmissionRead["value"][number]>> }>();
type AdmissionRead = Awaited<ReturnType<ReturnType<NativeRpc["getMultipleAccounts"]>["send"]>>;
const accountHash = (value: Uint8Array) => `0x${createHash("sha256").update(value).digest("hex")}`;
export function nativeDeploymentCurrencyHashV1(currency: Currency): string {
  const immutable = Object.fromEntries(Object.entries(currency).filter(([key]) =>
    !["minedTotal", "latestEpoch", "seededCount", "lastSeededEpoch"].includes(key)));
  return accountHash(utf8(JSON.stringify(immutable, (_, value: unknown) =>
    typeof value === "bigint" ? value.toString() : value)));
}
/** Validates and freezes a trusted deployment manifest; performs no RPC. */
export function copyNativeDeploymentAdmissionV1(value: NativeDeploymentAdmissionV1): NativeDeploymentAdmissionV1 {
  const shape = (item: unknown, keys: string) => {
    if (!item || typeof item !== "object" || Array.isArray(item)
      || Object.keys(item).sort().join(" ") !== keys.split(" ").sort().join(" "))
      throw new Error("Deployment admission pin shape differs");
  };
  const hash = (item: unknown) => {
    if (typeof item !== "string" || !/^0x[0-9a-f]{64}$/.test(item))
      throw new Error("Deployment admission requires explicit SHA256 pins");
    return item;
  };
  shape(value, "version genesis currency mint tokenProgram decimals immutableCurrencySha256 programs");
  if (value.version !== 1 || !Number.isInteger(value.decimals) || value.decimals < 0 || value.decimals > 19)
    throw new Error("Deployment admission version or native decimal units differ");
  address(value.genesis); address(value.currency); address(value.mint); address(value.tokenProgram);
  if (value.tokenProgram !== CLASSIC_TOKEN && value.tokenProgram !== EXTENSIONS_TOKEN)
    throw new Error("Deployment admission token program is unsupported");
  shape(value.programs, "mining gate token associated");
  const pin = (item: NativeExecutablePinV1): NativeExecutablePinV1 => {
    shape(item, item?.programData === undefined ? "owner accountSha256 codeSha256" : "owner accountSha256 codeSha256 programData");
    const owner = address(item.owner);
    if (owner !== UPGRADEABLE_LOADER && !LEGACY_LOADERS.includes(owner))
      throw new Error("Deployment admission loader is unsupported");
    if ((owner === UPGRADEABLE_LOADER) !== (item.programData !== undefined))
      throw new Error("Deployment admission requires the exact loader/ProgramData policy");
    const programData = item.programData;
    if (programData) {
      shape(programData, "address accountSha256 upgradeAuthority");
      address(programData.address);
      if (programData.upgradeAuthority !== null) address(programData.upgradeAuthority);
    }
    return Object.freeze({ owner, accountSha256: hash(item.accountSha256), codeSha256: hash(item.codeSha256),
      ...(programData ? { programData: Object.freeze({ address: programData.address,
        accountSha256: hash(programData.accountSha256), upgradeAuthority: programData.upgradeAuthority }) } : {}) });
  };
  return Object.freeze({ version: 1, genesis: value.genesis, currency: value.currency, mint: value.mint,
    tokenProgram: value.tokenProgram, decimals: value.decimals, immutableCurrencySha256: hash(value.immutableCurrencySha256),
    programs: Object.freeze({ mining: pin(value.programs.mining), gate: pin(value.programs.gate),
      token: pin(value.programs.token), associated: pin(value.programs.associated) }) });
}
function immutableNativeAdmissionOptions<T extends { deploymentAdmission?: NativeDeploymentAdmissionV1 }>(options: T): T {
  return options.deploymentAdmission === undefined ? options
    : Object.freeze({ ...options, deploymentAdmission: copyNativeDeploymentAdmissionV1(options.deploymentAdmission) });
}
type AdmissionAccount = { owner: Address; executable: boolean; space: bigint; data: readonly [string, string] };
/** A finite observation, not a transport factory, inclusion promise or mining-ready result. */
async function readNativeDeploymentV1(options: {
  rpc: NativeRpc; boundaryRpcs: NativeClientOptions["boundaryRpcs"]; currency: Address;
  deploymentAdmission: NativeDeploymentAdmissionV1; epoch?: Address;
}, minimumContextSlot: bigint = 0n, requireSeed = true): Promise<{ minimumContextSlot: bigint; currency: Currency; epoch?: Epoch }> {
  if (typeof minimumContextSlot !== "bigint" || minimumContextSlot < 0n || minimumContextSlot > (1n << 64n) - 1n)
    throw new Error("Deployment admission read fence must be native u64");
  const pins = copyNativeDeploymentAdmissionV1(options.deploymentAdmission);
  const suppliedProviders = options.boundaryRpcs;
  if (!suppliedProviders || suppliedProviders.length !== 2 || suppliedProviders[0].identity === suppliedProviders[1].identity
    || suppliedProviders[0].rpc === suppliedProviders[1].rpc)
    throw new Error("Deployment admission requires distinct boundary identities and transports");
  options = { ...options };
  const providers = suppliedProviders.map(provider => ({ ...provider }));
  if (pins.currency !== options.currency) throw new Error("Deployment admission currency pin differs");
  const [supply, supplyBump] = await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [utf8("native-supply"), addrBytes(pins.currency)] });
  const programs: Array<readonly [Address, NativeExecutablePinV1]> = [
    [PROGRAM, pins.programs.mining], [TOKEN_GATE, pins.programs.gate],
    [pins.tokenProgram, pins.programs.token], [ASSOCIATED, pins.programs.associated],
  ];
  const accounts = [...programs.flatMap(([program, pin]) => [program, ...(pin.programData ? [pin.programData.address] : [])]),
    pins.currency, pins.mint, supply, ...(options.epoch ? [options.epoch] : [])];
  if (new Set(accounts).size !== accounts.length) throw new Error("Deployment admission account identities alias");
  const compare = (value: unknown) => JSON.stringify(value, (_, item: unknown) =>
    typeof item === "bigint" ? item.toString() : item);
  const codeAccounts = new Set(programs.map(([program, pin]) => pin.programData ? pin.programData.address : program));
  const codeKey = compare([pins.genesis, pins.programs]);
  const known = verifiedCode.get(codeKey);
  let sliced = known !== undefined && Date.now() - known.at < VERIFIED_CODE_MS;
  /** One endpoint's finalized accounts; sliced code accounts are replaced by their verified
   * bytes when everything the slice shows is unchanged, and otherwise read again in full. */
  const snapshot = async (rpc: NativeRpc): Promise<AdmissionRead> => {
    if (await rpc.getGenesisHash().send() !== pins.genesis) throw new Error("Deployment admission RPC genesis differs");
    const slice = sliced && known ? { dataSlice: { offset: 0, length: CODE_SLICE_BYTES } } : {};
    const read = await rpc.getMultipleAccounts(accounts,
      { commitment: "finalized", encoding: "base64", minContextSlot: minimumContextSlot, ...slice }).send();
    if (typeof read.context.slot !== "bigint" || read.context.slot < minimumContextSlot || read.context.slot > (1n << 64n) - 1n
      || read.value.length !== accounts.length || read.value.some(item => item === null))
      throw new Error("Deployment admission finalized account or context is missing/stale");
    if (!("dataSlice" in slice) || !known) return read;
    const value = read.value.map((item, index) => {
      const shown = Buffer.from(item!.data[0], "base64");
      if (BigInt(shown.length) === item!.space) return item;
      const verified = known.accounts.get(accounts[index]!);
      if (!verified || !codeAccounts.has(accounts[index]!) || verified.owner !== item!.owner
        || verified.executable !== item!.executable || verified.space !== item!.space
        || !Buffer.from(verified.data[0], "base64").subarray(0, shown.length).equals(shown))
        return undefined;
      return { ...item!, data: verified.data };
    });
    if (value.some(item => item === undefined)) {
      // Something the slice shows changed (or a state account outgrew it): read it all again,
      // and let the full comparison against the pins decide.
      verifiedCode.delete(codeKey);
      sliced = false;
      return snapshot(rpc);
    }
    return { ...read, value } as AdmissionRead;
  };
  // All three snapshots must come from one finalized slot. A live cluster finalizes new
  // slots while they are read, so they are read together and reread (a bounded number of
  // times) until their slots agree; identical slots with different accounts never pass.
  let first: Awaited<ReturnType<typeof snapshot>>;
  for (let attempt = 1; ; attempt++) {
    const [primary, ...observed] = await Promise.all([options.rpc, ...providers.map(provider => provider.rpc)].map(snapshot));
    first = primary!;
    if (observed.every(item => item.context.slot === first.context.slot)) {
      if (observed.some(item => compare(item.value) !== compare(first.value)))
        throw new Error("Deployment admission finalized snapshots disagree");
      break;
    }
    if (attempt >= ADMISSION_SNAPSHOT_ATTEMPTS)
      throw new Error("Deployment admission finalized snapshots disagree");
  }
  const bank = new Map(accounts.map((key, index) => [key, first.value[index]!]));
  const bytes = (key: Address, owner: Address, executable: boolean) => {
    const account: AdmissionAccount | undefined = bank.get(key);
    if (!account || account.owner !== owner || account.executable !== executable || account.data[1] !== "base64")
      throw new Error("Deployment admission account owner/executable/encoding differs");
    const data = new Uint8Array(getBase64Encoder().encode(account.data[0]));
    if (account.space !== BigInt(data.length)) throw new Error("Deployment admission account layout differs");
    return data;
  };
  for (const [program, pin] of programs) {
    const encoded = bytes(program, pin.owner, true);
    if (accountHash(encoded) !== pin.accountSha256) throw new Error("Deployment admission executable account hash differs");
    let code = encoded;
    if (pin.programData) {
      const canonical = (await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER, seeds: [addrBytes(program)] }))[0];
      const linked = getStructDecoder([["kind", getU32Decoder()], ["address", getAddressDecoder()]]).decode(encoded);
      if (encoded.length !== 36 || linked.kind !== 2 || linked.address !== pin.programData.address || linked.address !== canonical)
        throw new Error("Deployment admission ProgramData link differs");
      const data = bytes(linked.address, UPGRADEABLE_LOADER, false);
      // Pinned loader-v3 UpgradeableLoaderState: Program=36B; ProgramData metadata=45B.
      const metadata = getStructDecoder([["kind", getU32Decoder()], ["slot", getU64Decoder()],
        ["hasAuthority", getU8Decoder()], ["authority", getAddressDecoder()]]).decode(data);
      if (data.length <= 45 || metadata.kind !== 3 || metadata.slot > first.context.slot
        || metadata.hasAuthority > 1 || (metadata.hasAuthority === 0 ? null : metadata.authority) !== pin.programData.upgradeAuthority
        || accountHash(data) !== pin.programData.accountSha256)
        throw new Error("Deployment admission ProgramData metadata/hash/upgrade authority differs");
      code = data.slice(45);
    }
    if (code.length < 4 || code[0] !== 0x7f || code[1] !== 0x45 || code[2] !== 0x4c || code[3] !== 0x46
      || accountHash(code) !== pin.codeSha256) throw new Error("Deployment admission program code hash differs");
  }
  // Every code account now matches its pin: later reads of this run may slice it.
  if (!sliced) verifiedCode.set(codeKey, { at: Date.now(),
    accounts: new Map([...codeAccounts].map((key) => [key, bank.get(key)!])) });
  const program = new Program<Solana>(idl, { rpc: options.rpc });
  const gate = new Program<CoremineTokenGate>(gateIdl, { rpc: options.rpc });
  const currencyBytes = bytes(pins.currency, PROGRAM, false), supplyBytes = bytes(supply, TOKEN_GATE, false);
  if (currencyBytes.length !== program.account.nativeCurrency.size || supplyBytes.length !== gate.account.nativeSupply.size)
    throw new Error("Deployment admission native state layout is unsupported");
  const currency = program.coder.accounts.decode<Currency>("nativeCurrency", currencyBytes);
  const schedule = gate.coder.accounts.decode<IdlAccounts<CoremineTokenGate>["nativeSupply"]>("nativeSupply", supplyBytes);
  const [canonical, currencyBump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [utf8("native-currency"), addrBytes(currency.founder), new Uint8Array(currency.identity)] });
  if (canonical !== pins.currency || currency.bump !== currencyBump || hex(new Uint8Array(currency.genesis)) !== hex(new Uint8Array(getBase58Encoder().encode(pins.genesis)))
    || currency.mint !== pins.mint || currency.supply !== supply || currency.decimals !== pins.decimals
    || nativeDeploymentCurrencyHashV1(currency) !== pins.immutableCurrencySha256)
    throw new Error("Deployment admission immutable currency domain/configuration differs");
  if (schedule.currency !== pins.currency || schedule.mint !== pins.mint || schedule.bump !== supplyBump || schedule.decimals !== pins.decimals
    || schedule.epochBudget !== currency.epochBudget || schedule.workWindow !== currency.workWindow
    || schedule.eraLength !== currency.eraLength || schedule.earliestStart !== currency.earliestStart
    || schedule.airdropCeiling !== currency.airdropCeiling || schedule.minedLifetime !== currency.minedLifetime
    || schedule.minedTotal !== currency.minedTotal || schedule.minedTotal > schedule.minedLifetime)
    throw new Error("Deployment admission Gate schedule/binding differs");
  const mintBytes = bytes(pins.mint, pins.tokenProgram, false);
  if (mintBytes.length !== getMintSize()) throw new Error("Deployment admission requires the supported fixed mint layout");
  const mint = getMintDecoder().decode(mintBytes);
  if (!mint.isInitialized || mint.decimals !== pins.decimals || !isSome(mint.mintAuthority)
    || mint.mintAuthority.value !== supply || isSome(mint.freezeAuthority)
    || mint.supply > schedule.minedTotal + schedule.airdropCeiling)
    throw new Error("Deployment admission mint authority/units/supply differs");
  let selectedEpoch: Epoch | undefined;
  if (options.epoch) {
    const encoded = bytes(options.epoch, PROGRAM, false);
    if (encoded.length !== program.account.nativeEpoch.size) throw new Error("Deployment admission epoch layout differs");
    const epoch = program.coder.accounts.decode<Epoch>("nativeEpoch", encoded);
    const [canonicalEpoch, epochBump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-epoch"), addrBytes(pins.currency), new Uint8Array(getU64Encoder().encode(epoch.number))] });
    if (epoch.bump !== epochBump || epoch.currency !== pins.currency || epoch.number === 0n || options.epoch !== canonicalEpoch || (requireSeed && !new Uint8Array(epoch.seed).some(Boolean)))
      throw new Error("Deployment admission selected epoch domain/seed differs");
    selectedEpoch = epoch;
  }
  return { minimumContextSlot: first.context.slot, currency, ...(selectedEpoch ? { epoch: selectedEpoch } : {}) };
}
export async function admitNativeDeploymentV1(options: Parameters<typeof readNativeDeploymentV1>[0], minimumContextSlot: bigint = 0n) {
  const admitted = await readNativeDeploymentV1(options, minimumContextSlot);
  return { minimumContextSlot: admitted.minimumContextSlot, ready_to_mine: false as const };
}
function admittedContext(observed: Awaited<ReturnType<typeof readNativeDeploymentV1>>) {
  return { context: { slot: observed.minimumContextSlot }, account: { data: observed.currency } };
}
function immutableEpochHash(epoch: Epoch): string {
  return accountHash(utf8(JSON.stringify(Object.fromEntries(Object.entries(epoch).filter(([key]) =>
    !["count", "collectedCount", "digest"].includes(key))), (_, value: unknown) =>
    typeof value === "bigint" ? value.toString() : value)));
}

export type ClientState =
  | "committed"
  | "waiting-boundary"
  | "submitted"
  | "pending"
  | "verified"
  | "admitted"
  | "waiting-finality"
  | "collected"
  | "closed"
  | "expired"
  | "paused";
export interface NativePaidTipPlanV1 {
  amount: bigint;
  payee: Address | null;
  /** Actual recipient signature over the published complete native consent. */
  detachedConsent?: Uint8Array;
  /** Explicit program authorization; separate checkpoint wire, never fake key bytes. */
  pdaAuthorization?: NativePdaWorkerAuthorizationV1;
}
export interface NativeClientOptions {
  rpc: NativeRpc;
  boundaryRpcs: readonly [
    { identity: string; rpc: NativeRpc },
    { identity: string; rpc: NativeRpc },
  ];
  signer: TransactionSigner;
  currency: Address;
  epoch: Address;
  recipient: Address;
  directory: string;
  minerExecutable: string;
  maximumPriorityMicroLamports: bigint;
  /** Optional per-transaction policy; separate immutable journey binding. */
  miningBudget?: NativeMiningBudgetV1;
  /** Opt-in actual finalized deployment observation; absent keeps legacy behavior. */
  deploymentAdmission?: NativeDeploymentAdmissionV1;
  recoverRent?: boolean;
  /** Optional atomic cleanup of one direct zero-tip journey, after final collection.
   * Independent cleanup remains the default and the unsigned-refusal fallback. */
  cleanupMode?: "independent" | "atomic-direct-v1";
  paidTip?: NativePaidTipPlanV1;
  aggregate?: NativeAggregatePlanV1;
  /** Aborting it stops a running native miner (its whole process group) and fails that step;
   * the journey's journals resume it later. */
  abortSignal?: AbortSignal;
}
export interface NativeMiningBudgetV1 {
  maximumFeeLamports: bigint;
  maximumRentLamports: bigint;
  reserveLamports: bigint;
}
function immutableMiningBudgetOptions(options: NativeClientOptions): NativeClientOptions {
  const supplied = options.miningBudget;
  if (supplied === undefined) return options;
  options = { ...options, miningBudget: supplied };
  if (typeof supplied !== "object" || supplied === null || Array.isArray(supplied)
    || Object.keys(supplied).sort().join(" ") !== "maximumFeeLamports maximumRentLamports reserveLamports")
    throw new Error("Mining budget fields differ");
  const budget = { maximumFeeLamports: supplied.maximumFeeLamports,
    maximumRentLamports: supplied.maximumRentLamports, reserveLamports: supplied.reserveLamports };
  if (Object.values(budget).some((value) => typeof value !== "bigint" || value < 0n || value > (1n << 64n) - 1n)
    || budget.maximumFeeLamports === 0n)
    throw new Error("Mining budget must contain a positive fee cap and native u64 rent/reserve limits");
  if (typeof options.maximumPriorityMicroLamports !== "bigint" || options.maximumPriorityMicroLamports < 0n
    || options.maximumPriorityMicroLamports > (1n << 64n) - 1n)
    throw new Error("Budgeted mining priority cap must be native u64 micro-lamports");
  assertNativeBudgetSigner(options.signer);
  if (options.paidTip?.pdaAuthorization)
    throw new Error("Budgeted PDA controller debit is unbounded; no pre-work admission");
  return Object.freeze({ ...options, miningBudget: Object.freeze({
    maximumFeeLamports: budget.maximumFeeLamports,
    maximumRentLamports: budget.maximumRentLamports,
    reserveLamports: budget.reserveLamports,
  }) });
}
export interface NativeEpochStepOptionsV1 {
  rpc: NativeRpc;
  signer: TransactionPartialSigner;
  currency: Address;
  expectedGenesis: string;
  directory: string;
  maximumPriorityMicroLamports: bigint;
  maximumTransactionFeeLamports: bigint;
  maximumEpochRentLamports: bigint;
  balanceReserveLamports: bigint;
  deploymentAdmission?: NativeDeploymentAdmissionV1;
  boundaryRpcs?: NativeClientOptions["boundaryRpcs"];
}
export interface NativeEpochStepResultV1 {
  state: "pending" | "waiting-start" | "waiting-starting-block" | "waiting-starting-hash" | "seeded-epoch";
  nextAction: "refresh" | "retry-later" | "open-single-epoch";
  ready_to_mine: false;
  epoch?: Address;
  epochNumber?: string;
  minimumContextSlot: string;
}

/** One finite, journaled start/seed step. Callers provide transports; no loop or miner is started. */
export async function stepNativeEpochV1(options: NativeEpochStepOptionsV1, minimumContextSlot: bigint = 0n): Promise<NativeEpochStepResultV1> {
  if (typeof minimumContextSlot !== "bigint" || minimumContextSlot < 0n || minimumContextSlot > (1n << 64n) - 1n)
    throw new Error("Initial epoch read fence must be native u64");
  options = immutableNativeAdmissionOptions(Object.freeze({ ...options }));
  assertNativeBudgetSigner(options.signer);
  for (const value of [options.maximumPriorityMicroLamports, options.maximumTransactionFeeLamports,
      options.maximumEpochRentLamports, options.balanceReserveLamports])
    if (typeof value !== "bigint" || value < 0n || value > (1n << 64n) - 1n)
      throw new Error("Epoch fee/rent policy must contain native u64 lamports");
  if (options.maximumTransactionFeeLamports === 0n) throw new Error("Epoch transaction fee cap must be positive");
  address(options.currency); address(options.signer.address); address(options.expectedGenesis);
  let initiallyAdmitted: Awaited<ReturnType<typeof readNativeDeploymentV1>> | undefined;
  if (options.deploymentAdmission) {
    if (!options.boundaryRpcs) throw new Error("Deployment admission boundary providers are missing");
    const admitted = await readNativeDeploymentV1({ rpc: options.rpc, currency: options.currency, boundaryRpcs: options.boundaryRpcs,
      deploymentAdmission: options.deploymentAdmission }, minimumContextSlot);
    minimumContextSlot = admitted.minimumContextSlot;
    initiallyAdmitted = admitted;
  }
  const program = new Program<Solana>(idl, { rpc: options.rpc });
  const store = new CheckpointFile<JourneyCheckpoint>(options.directory, {
    filename: "epoch-bootstrap-v1.json", decode: decodeCheckpoint,
    initial: (binding) => ({ version: 1, binding, completedActions: [] }),
  });
  const release = await store.lock();
  try {
    const first = initiallyAdmitted ? admittedContext(initiallyAdmitted)
      : await program.account.nativeCurrency.fetchAndContext(options.currency, { commitment: "finalized",
        ...(minimumContextSlot > 0n ? { minContextSlot: minimumContextSlot } : {}) });
    const genesis = await options.rpc.getGenesisHash().send();
    if (genesis !== options.expectedGenesis
      || hex(new Uint8Array(getBase58Encoder().encode(genesis))) !== hex(new Uint8Array(first.account.data.genesis)))
      throw new Error("Epoch caller genesis differs from immutable currency domain");
    const canonical = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-currency"), addrBytes(first.account.data.founder), new Uint8Array(first.account.data.identity)] }))[0];
    if (canonical !== options.currency) throw new Error("Currency is not its canonical Mine PDA");
    const immutable = Object.fromEntries(Object.entries(first.account.data).filter(([key]) =>
      !["minedTotal", "latestEpoch", "seededCount", "lastSeededEpoch"].includes(key)));
    const binding = createHash("sha256").update(JSON.stringify({ kind: "native-epoch-bootstrap-v1", program: PROGRAM,
      currency: options.currency, genesis, payer: options.signer.address, immutable,
      ...(options.deploymentAdmission ? { deploymentAdmission: options.deploymentAdmission } : {}),
      policy: [options.maximumPriorityMicroLamports, options.maximumTransactionFeeLamports,
        options.maximumEpochRentLamports, options.balanceReserveLamports] },
      (_, value: unknown) => typeof value === "bigint" ? value.toString() : value)).digest("hex");
    const state = await store.load(binding);
    if (state.failure) throw new Error(`Retained epoch transaction failure: ${state.failure}`);
    const previous = BigInt(state.minimumContextSlot ?? "0");
    const floor = minimumContextSlot > previous ? minimumContextSlot : previous;
    state.minimumContextSlot = (first.context.slot > floor ? first.context.slot : floor).toString();
    await store.save(state);
    if (options.deploymentAdmission && floor > minimumContextSlot) {
      const admitted = await admitNativeDeploymentV1({ rpc: options.rpc, currency: options.currency, boundaryRpcs: options.boundaryRpcs!,
        deploymentAdmission: options.deploymentAdmission }, floor);
      state.minimumContextSlot = admitted.minimumContextSlot.toString();
      await store.save(state);
    }
    const result = (status: NativeEpochStepResultV1["state"], nextAction: NativeEpochStepResultV1["nextAction"],
      epoch?: Address, number?: bigint): NativeEpochStepResultV1 => ({ state: status, nextAction,
      ready_to_mine: false, minimumContextSlot: state.minimumContextSlot ?? "0", ...(epoch ? { epoch } : {}), ...(number === undefined ? {} : { epochNumber: number.toString() }) });
    const budget = (rent: bigint) => ({ maximumFeeLamports: options.maximumTransactionFeeLamports,
      additionalDebitLamports: rent, reserveLamports: options.balanceReserveLamports });
    const admitBeforeTransaction = async () => {
      if (!options.deploymentAdmission) return;
      const admitted = await admitNativeDeploymentV1({ rpc: options.rpc, currency: options.currency,
        boundaryRpcs: options.boundaryRpcs!, deploymentAdmission: options.deploymentAdmission },
        BigInt(state.minimumContextSlot ?? "0"));
      state.minimumContextSlot = admitted.minimumContextSlot.toString();
      await store.save(state);
    };
    const epochRent = async (): Promise<bigint> => {
      const value = await options.rpc.getMinimumBalanceForRentExemption(BigInt(program.account.nativeEpoch.size)).send();
      if (typeof value !== "bigint" || value < 0n || value > options.maximumEpochRentLamports)
        throw new Error("Actual epoch rent is unavailable or exceeds caller cap");
      return value;
    };
    // A start or seed another miner landed first is rewound to a reread, not retained.
    const lostRace = (pending: { wireBase64: string }, rpcError: unknown) =>
      isLostEpochRaceFailureV1(pending.wireBase64, rpcError);
    if (state.pending) {
      const tx = new DurableTransactions(options.rpc, options.signer, store, state, options.maximumPriorityMicroLamports,
        undefined, lostRace);
      if (await tx.reconcile(false) !== "pending") return result("pending", "refresh");
      const rent = state.pending?.action.startsWith("epoch-start:") ? await epochRent() : 0n;
      await admitBeforeTransaction();
      await new DurableTransactions(options.rpc, options.signer, store, state,
        options.maximumPriorityMicroLamports, budget(rent), lostRace).reconcile();
      return result("pending", "refresh");
    }
    const reads = { commitment: "finalized" as const, minContextSlot: BigInt(state.minimumContextSlot ?? "0") };
    const observed = options.deploymentAdmission
      ? admittedContext(await readNativeDeploymentV1({ rpc: options.rpc, currency: options.currency,
        boundaryRpcs: options.boundaryRpcs!, deploymentAdmission: options.deploymentAdmission }, reads.minContextSlot))
      : await program.account.nativeCurrency.fetchAndContext(options.currency, reads);
    const currency = observed.account.data;
    if (observed.context.slot < reads.minContextSlot) throw new Error("Currency reader did not meet durable fence");
    state.minimumContextSlot = observed.context.slot.toString();
    let clock = await fetchSysvarClock(options.rpc,
      { ...reads, minContextSlot: observed.context.slot });
    if (clock.unixTimestamp < 0n || clock.slot < observed.context.slot)
      throw new Error("Native Clock is outside supported time/fence domain");
    state.minimumContextSlot = clock.slot.toString();
    const deriveEpoch = async (number: bigint) => (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-epoch"), addrBytes(options.currency), new Uint8Array(getU64Encoder().encode(number))] }))[0];
    let latest: Address = PROGRAM;
    let stored: Epoch | undefined;
    if (currency.latestEpoch > 0n) {
      latest = await deriveEpoch(currency.latestEpoch);
      if (options.deploymentAdmission) {
        const observedEpoch = await readNativeDeploymentV1({ rpc: options.rpc, currency: options.currency,
          epoch: latest, boundaryRpcs: options.boundaryRpcs!, deploymentAdmission: options.deploymentAdmission }, clock.slot, false);
        if (observedEpoch.currency.latestEpoch !== currency.latestEpoch || !observedEpoch.epoch)
          throw new Error("Deployment admission latest epoch changed; refresh required");
        stored = observedEpoch.epoch;
        clock = await fetchSysvarClock(options.rpc, { ...reads, minContextSlot: observedEpoch.minimumContextSlot });
        if (clock.slot < observedEpoch.minimumContextSlot || clock.unixTimestamp < 0n) throw new Error("Admitted epoch Clock did not meet durable fence");
      } else {
        const epoch = await program.account.nativeEpoch.fetchAndContext(latest, { ...reads, minContextSlot: clock.slot });
        if (epoch.context.slot < clock.slot) throw new Error("Epoch reader did not meet durable fence");
        stored = epoch.account.data;
        clock = await fetchSysvarClock(options.rpc, { ...reads, minContextSlot: epoch.context.slot });
        if (clock.slot < epoch.context.slot || clock.unixTimestamp < 0n)
          throw new Error("Final epoch Clock did not meet durable fence");
      }
      if (stored.currency !== options.currency || stored.number !== currency.latestEpoch)
        throw new Error("Canonical latest epoch belongs to another currency/number");
      state.minimumContextSlot = clock.slot.toString();
      if (clock.unixTimestamp < stored.commitDeadline && new Uint8Array(stored.seed).some(Boolean)) {
        await store.save(state);
        return result("seeded-epoch", "open-single-epoch", latest, stored.number);
      }
      if (clock.unixTimestamp < stored.commitDeadline && clock.slot <= stored.startSlot) {
        await store.save(state);
        return result("waiting-starting-block", "retry-later", latest, stored.number);
      }
    } else if (clock.unixTimestamp < currency.earliestStart) {
      await store.save(state);
      return result("waiting-start", "retry-later");
    }
    let expiredStartingHash = false;
    if (stored && clock.unixTimestamp < stored.commitDeadline && clock.slot > stored.startSlot
      && !new Uint8Array(stored.seed).some(Boolean)) {
      const history = await options.rpc.getAccountInfo(SLOT_HASHES,
        { commitment: "finalized", encoding: "base64", minContextSlot: clock.slot }).send();
      const account = history.value;
      if (history.context.slot < clock.slot || !account || account.executable
        || account.owner !== address("Sysvar1111111111111111111111111111111111111")
        || account.data[1] !== "base64")
        throw new Error("Finalized canonical SlotHashes context or metadata differs");
      const data = getBase64Encoder().encode(account.data[0]);
      if (data.length < 8 || data.length > 20488 || account.space !== BigInt(data.length))
        throw new Error("Finalized SlotHashes size differs");
      // Solana's retained-history length is u64. The pinned sysvars convenience
      // decoder uses a u32 array prefix, so compose the real wire format explicitly.
      const count = getU64Decoder().decode(data);
      if (count > 512n || data.length < 8 + Number(count) * 40)
        throw new Error("Finalized SlotHashes count or entries differ");
      const entries = getArrayDecoder(getStructDecoder([
        ["slot", getU64Decoder()], ["hash", getBlockhashDecoder()],
      ]), { size: getU64Decoder() }).decode(data);
      if (entries.length !== Number(count) || entries.some((entry, index) =>
        entry.slot >= history.context.slot || (index > 0 && entries[index - 1].slot <= entry.slot)))
        throw new Error("Finalized SlotHashes contains future, duplicate or unordered entries");
      expiredStartingHash = entries.length > 0
        && !entries.some((entry) => entry.slot === stored.startSlot)
        && entries[entries.length - 1].slot > stored.startSlot;
      clock = await fetchSysvarClock(options.rpc, { ...reads, minContextSlot: history.context.slot });
      if (clock.slot < history.context.slot || clock.unixTimestamp < 0n)
        throw new Error("Finalized history Clock did not meet durable fence");
      state.minimumContextSlot = clock.slot.toString();
    }
    await store.save(state);
    const starting = !stored || clock.unixTimestamp >= stored.commitDeadline || expiredStartingHash;
    const number = starting ? currency.latestEpoch + 1n : currency.latestEpoch;
    if (number > (1n << 64n) - 1n) throw new Error("Next epoch exceeds u64");
    const epoch = starting ? await deriveEpoch(number) : latest;
    const last = currency.lastSeededEpoch > 0n ? await deriveEpoch(currency.lastSeededEpoch) : PROGRAM;
    const instruction = starting ? program.instruction.startEpoch(number, { accounts: {
      payer: options.signer.address, currency: options.currency, epoch,
      previousEpoch: latest, lastSeededEpoch: last, slotHashes: SLOT_HASHES, systemProgram: SYSTEM,
    } }) : program.instruction.fixSeed({ accounts: { currency: options.currency, epoch, slotHashes: SLOT_HASHES } });
    try {
      await admitBeforeTransaction();
      await new DurableTransactions(options.rpc, options.signer, store, state, options.maximumPriorityMicroLamports,
        budget(starting ? await epochRent() : 0n), lostRace).submit(`${starting ? "epoch-start" : "epoch-seed"}:${number}`, instruction);
    } catch (thrownObject) {
      const error = thrownObject instanceof Error ? thrownObject : new Error(`Non-Error epoch refusal: ${String(thrownObject)}`);
      const unavailable = idl.errors.find((entry) => entry.name === "SeedUnavailable");
      if (!starting && unavailable && error instanceof SimulationRefused && error.instructionCustomError(2, unavailable.code))
        return result("waiting-starting-hash", "retry-later", epoch, number);
      // Another miner's start or seed can be ahead of the finalized reads, so this one already
      // fails in simulation (the step is the third instruction, after the compute budget). Wait
      // and reread, but only when the confirmed chain shows that step; otherwise the refusal stands.
      const refused = error instanceof SimulationRefused ? customInstructionFailure(error.rpcError) : undefined;
      if (refused?.index === 2 && isLostEpochRaceV1(starting ? "start_epoch" : "fix_seed", refused.code)) {
        // At least as new as the reads the simulation followed (an RPC pool may lag).
        const confirmed = { commitment: "confirmed" as const, minContextSlot: BigInt(state.minimumContextSlot ?? "0") };
        const now = await program.account.nativeCurrency.fetch(options.currency, confirmed);
        const seeded = starting ? undefined : await program.account.nativeEpoch.fetchNullable(epoch, confirmed)
          .then((read) => read.exists && new Uint8Array(read.data.seed).some(Boolean));
        if (epochRaceWonByAnotherV1({ starting, number }, { latestEpoch: now.data.latestEpoch, seeded }))
          return result("pending", "retry-later", epoch, number);
      }
      throw error;
    }
    // A successful/finalized start or seed call may race a competing caller or be
    // an idempotent no-op. Only a later finalized account read hands an epoch off.
    return result("pending", "refresh", epoch, number);
  } finally {
    await release();
  }
}

export interface NativeMiningStepOptionsV1 extends Omit<NativeClientOptions, "epoch" | "miningBudget"> {
  expectedGenesis: string;
  miningBudget: NativeMiningBudgetV1;
}
export type NativeMiningStepResultV1 =
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; state: ClientState; ready_to_mine: false };
interface NativeActiveEpochV1 {
  epoch: Address;
  number: string;
  seed: string;
}
interface NativeSelectionCheckpointV1 extends JourneyCheckpoint {
  kind: "native-active-epoch-v1";
  selected?: NativeActiveEpochV1;
}

/** One bootstrap or mining step. Selection is permanent for this private directory. */
export async function stepNativeMiningV1(supplied: NativeMiningStepOptionsV1): Promise<NativeMiningStepResultV1> {
  const selected = await selectNativeMiningV1(supplied, (client) => client.tick());
  return selected.phase === "bootstrap" ? selected : { phase: "mining", epoch: selected.epoch,
    epochNumber: selected.epochNumber, state: selected.value, ready_to_mine: false };
}
/** One bootstrap step, or, once this directory's epoch is selected, its opened single-epoch
 * client. A long-running caller ticks that client instead of re-admitting the deployment
 * and reselecting on every step. */
export async function openNativeMiningV1(supplied: NativeMiningStepOptionsV1): Promise<
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; client: NativeMiningClient; ready_to_mine: false }> {
  const selected = await selectNativeMiningV1(supplied, async (client) => client);
  return selected.phase === "bootstrap" ? selected : { phase: "mining", epoch: selected.epoch,
    epochNumber: selected.epochNumber, client: selected.value, ready_to_mine: false };
}
async function selectNativeMiningV1<T>(supplied: NativeMiningStepOptionsV1,
  use: (client: NativeMiningClient) => Promise<T>): Promise<
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; value: T }> {
  if (!supplied.miningBudget) throw new Error("Combined native mining requires a mining budget");
  if (Object.hasOwn(supplied, "epoch")) throw new Error("Combined mining cannot override its selected epoch");
  const copied = immutableNativeAdmissionOptions(immutableMiningBudgetOptions({ ...supplied, epoch: PROGRAM,
    ...(supplied.paidTip ? { paidTip: { ...supplied.paidTip,
      ...(supplied.paidTip.detachedConsent ? { detachedConsent: Uint8Array.from(supplied.paidTip.detachedConsent) } : {}) } } : {}),
    ...(supplied.aggregate ? { aggregate: copyNativeAggregatePlanV1(supplied.aggregate) } : {}),
  }));
  assertNativeBudgetSigner(copied.signer);
  const policy = copied.miningBudget!;
  const expectedGenesis = address(supplied.expectedGenesis);
  const initialAdmission = copied.deploymentAdmission
    ? await readNativeDeploymentV1({ rpc: copied.rpc, currency: copied.currency, boundaryRpcs: copied.boundaryRpcs,
      deploymentAdmission: copied.deploymentAdmission }) : undefined;
  const admissionFloor = initialAdmission?.minimumContextSlot ?? 0n;
  const program = new Program<Solana>(idl, { rpc: copied.rpc });
  const store = new CheckpointFile<NativeSelectionCheckpointV1>(copied.directory, {
    filename: "active-epoch-v1.json",
    initial: binding => ({ version: 1, binding, kind: "native-active-epoch-v1", completedActions: [] }),
    decode: (text, binding) => {
      const decoded = decodeCheckpoint(text, binding);
      if (Reflect.get(decoded, "kind") !== "native-active-epoch-v1" || decoded.pending
        || decoded.completedActions.length !== 0 || decoded.collected !== undefined || decoded.paused !== undefined)
        throw new Error("Active epoch journal shape differs; no legacy adoption");
      const selected: unknown = Reflect.get(decoded, "selected");
      if (selected !== undefined) {
        if (typeof selected !== "object" || selected === null || Array.isArray(selected)
          || Object.keys(selected).sort().join(" ") !== "epoch number seed"
          || !("epoch" in selected) || typeof selected.epoch !== "string"
          || !("number" in selected) || typeof selected.number !== "string" || !/^[1-9][0-9]*$/.test(selected.number)
          || BigInt(selected.number) > (1n << 64n) - 1n
          || !("seed" in selected) || typeof selected.seed !== "string" || !/^[0-9a-f]{64}$/.test(selected.seed)
          || /^0+$/.test(selected.seed))
          throw new Error("Invalid active epoch identity");
        address(selected.epoch);
      }
      return decoded as NativeSelectionCheckpointV1;
    },
  });
  const release = await store.lock();
  try {
    const genesis = await copied.rpc.getGenesisHash().send();
    const first = initialAdmission ? admittedContext(initialAdmission)
      : await program.account.nativeCurrency.fetchAndContext(copied.currency, { commitment: "finalized" });
    if (copied.deploymentAdmission && first.context.slot < admissionFloor) throw new Error("Deployment admission currency read is stale");
    if (genesis !== expectedGenesis || hex(new Uint8Array(getBase58Encoder().encode(genesis)))
      !== hex(new Uint8Array(first.account.data.genesis)))
      throw new Error("Combined native genesis differs from immutable currency domain");
    const canonical = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-currency"), addrBytes(first.account.data.founder), new Uint8Array(first.account.data.identity)] }))[0];
    if (canonical !== copied.currency) throw new Error("Currency is not its canonical Mine PDA");
    const configuration = (currency: Currency) => Object.fromEntries(Object.entries(currency).filter(([key]) =>
      !["minedTotal", "latestEpoch", "seededCount", "lastSeededEpoch"].includes(key)));
    const serialize = (value: unknown) => JSON.stringify(value,
      (_, item: unknown) => typeof item === "bigint" ? item.toString() : item);
    const immutable = serialize(configuration(first.account.data));
    const binding = createHash("sha256").update(serialize({ kind: "native-active-epoch-v1", program: PROGRAM,
      tokenGate: TOKEN_GATE, genesis, currency: copied.currency, payer: copied.signer.address, recipient: copied.recipient,
      ...(copied.deploymentAdmission ? { deploymentAdmission: copied.deploymentAdmission } : {}),
      configuration: immutable, miningBudget: policy, priorityCap: copied.maximumPriorityMicroLamports,
      recoverRent: copied.recoverRent ?? false, cleanupMode: copied.cleanupMode ?? "independent",
      aggregate: copied.aggregate ? nativeAggregateBindingV1(copied.aggregate) : null,
      paidTip: copied.paidTip ? { amount: copied.paidTip.amount, payee: copied.paidTip.payee,
        detachedConsent: copied.paidTip.detachedConsent ? hex(copied.paidTip.detachedConsent) : null } : null,
    })).digest("hex");
    const state = await store.load(binding);
    if (state.failure) throw new Error(`Retained active epoch failure: ${state.failure}`);
    let fence = BigInt(state.minimumContextSlot ?? "0");
    if (first.context.slot > fence) fence = first.context.slot;
    const retainFence = async (slot: bigint) => {
      if (slot < fence) throw new Error("Combined native reader did not meet durable fence");
      fence = slot; state.minimumContextSlot = fence.toString(); await store.save(state);
    };
    await retainFence(fence);
    let selected = state.selected;
    if (!selected) {
      try {
        await lstat(join(copied.directory, "mining"));
        throw new Error("Mining directory exists without a selected epoch; no adoption or switch");
      } catch (thrownObject) {
        if (!(thrownObject instanceof Error) || !("code" in thrownObject) || thrownObject.code !== "ENOENT")
          throw thrownObject instanceof Error ? thrownObject : new Error(String(thrownObject));
      }
      const bootstrap = await stepNativeEpochV1({ rpc: copied.rpc, signer: copied.signer, currency: copied.currency,
        expectedGenesis, directory: join(copied.directory, "bootstrap"),
        ...(copied.deploymentAdmission ? { deploymentAdmission: copied.deploymentAdmission, boundaryRpcs: copied.boundaryRpcs } : {}),
        maximumPriorityMicroLamports: copied.maximumPriorityMicroLamports,
        maximumTransactionFeeLamports: policy.maximumFeeLamports,
        maximumEpochRentLamports: policy.maximumRentLamports, balanceReserveLamports: policy.reserveLamports }, fence);
      const observedFence = BigInt(bootstrap.minimumContextSlot);
      await retainFence(observedFence > fence ? observedFence : fence);
      if (bootstrap.state !== "seeded-epoch") return { phase: "bootstrap", bootstrap, ready_to_mine: false };
      if (!bootstrap.epoch || !bootstrap.epochNumber) throw new Error("Seeded epoch handoff is incomplete");
      selected = { epoch: bootstrap.epoch, number: bootstrap.epochNumber, seed: "" };
    }
    const canonicalEpoch = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-epoch"), addrBytes(copied.currency), new Uint8Array(getU64Encoder().encode(BigInt(selected.number)))] }))[0];
    if (selected.epoch !== canonicalEpoch) throw new Error("Selected epoch is not its canonical currency/number PDA");
    const selectedAdmission = copied.deploymentAdmission ? await readNativeDeploymentV1({ rpc: copied.rpc,
      boundaryRpcs: copied.boundaryRpcs, currency: copied.currency, epoch: selected.epoch,
      deploymentAdmission: copied.deploymentAdmission }, fence) : undefined;
    if (selectedAdmission && !selectedAdmission.epoch) throw new Error("Admitted selected epoch is missing");
    const epoch = selectedAdmission ? { context: { slot: selectedAdmission.minimumContextSlot }, account: { data: selectedAdmission.epoch! } }
      : await program.account.nativeEpoch.fetchAndContext(selected.epoch, { commitment: "finalized", minContextSlot: fence });
    await retainFence(epoch.context.slot);
    const seed = hex(new Uint8Array(epoch.account.data.seed));
    if (epoch.account.data.currency !== copied.currency || epoch.account.data.number !== BigInt(selected.number)
      || /^0+$/.test(seed) || (state.selected && seed !== state.selected.seed))
      throw new Error("Finalized selected epoch domain or seed differs");
    const currency = selectedAdmission ? admittedContext(selectedAdmission)
      : await program.account.nativeCurrency.fetchAndContext(copied.currency, { commitment: "finalized", minContextSlot: fence });
    await retainFence(currency.context.slot);
    if (serialize(configuration(currency.account.data)) !== immutable)
      throw new Error("Finalized currency configuration differs");
    if (!state.selected) {
      const clock = await fetchSysvarClock(copied.rpc, { commitment: "finalized", minContextSlot: fence });
      await retainFence(clock.slot);
      if (clock.unixTimestamp < 0n || clock.unixTimestamp >= epoch.account.data.commitDeadline
        || currency.account.data.latestEpoch !== epoch.account.data.number)
        return { phase: "bootstrap", bootstrap: { state: "pending", nextAction: "refresh", ready_to_mine: false,
          minimumContextSlot: fence.toString() }, ready_to_mine: false };
      // Persist before opening the miner. Even a failed consent/funds check cannot
      // switch a later call to another epoch and abandon an existing journey.
      state.selected = { ...selected, seed };
      await store.save(state);
    }
    const client = await NativeMiningClient.open({ ...copied, directory: join(copied.directory, "mining"),
      epoch: selected.epoch }, fence);
    return { phase: "mining", epoch: selected.epoch, epochNumber: selected.number, value: await use(client) };
  } finally {
    await release();
  }
}

export class NativeMiningClient {
  readonly program: Program<Solana>;
  readonly store: CheckpointFile<JourneyCheckpoint>;
  private checkpoint?: JourneyCheckpoint;
  private genesis?: string;
  private lease?: JourneyLease;
  private readonly paidTip?: NativePaidTipPlanV1;
  private readonly cleanupMode: NativeClientOptions["cleanupMode"];
  readonly #aggregatePlan?: NativeAggregatePlanV1;
  private precomputeConsent?: Uint8Array;
  private preworkReceipt?:Address;
  private admittedEpochHash?: string;
  readonly #miningBudget?: Readonly<NativeMiningBudgetV1>;
  private constructor(readonly options: NativeClientOptions, private readonly initialReadFence: bigint = 0n) {
    this.program = new Program<Solana>(idl, { rpc: options.rpc });
    this.cleanupMode = options.cleanupMode;
    this.#miningBudget = options.miningBudget;
    this.#aggregatePlan = options.aggregate ? copyNativeAggregatePlanV1(options.aggregate) : undefined;
    this.paidTip=options.paidTip?Object.freeze({...options.paidTip,
      ...(options.paidTip.pdaAuthorization?{pdaAuthorization:Object.freeze({...options.paidTip.pdaAuthorization})}:{}),
      ...(options.paidTip.detachedConsent?{detachedConsent:Uint8Array.from(options.paidTip.detachedConsent)}:{})}):undefined;
    this.store = options.aggregate ? new CheckpointFile(options.directory, {
      filename:"aggregate-v1.json",
      initial:binding=>({version:1,binding,kind:"native-aggregate-v1",completedActions:[]}),
      decode:(text,binding)=>{
        const parsed:unknown=JSON.parse(text);
        if(typeof parsed!=="object" || parsed===null || !("kind" in parsed) || parsed.kind!=="native-aggregate-v1")
          throw new Error("Aggregate checkpoint kind differs; no legacy relabeling");
        return decodeCheckpoint(text,binding);
      },
    }) : options.paidTip ? new CheckpointFile(options.directory, {
      filename:options.paidTip.pdaAuthorization?"pda-paid-tip-v1.json":"paid-tip-v1.json",
      initial:binding=>({version:1,binding,kind:options.paidTip?.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1",recipientConsent:hex(this.precomputeConsent??new Uint8Array()),...(this.preworkReceipt?{pdaReceipt:this.preworkReceipt}:{}),completedActions:[]}),
      decode:(text,binding)=>{
        const parsed:unknown=JSON.parse(text);
        if(typeof parsed!=="object" || parsed===null || !("kind" in parsed) || parsed.kind!==(options.paidTip?.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1"))
          throw new Error("Paid-tip checkpoint kind differs; no legacy relabeling");
        const decoded=decodeCheckpoint(text,binding);
        if(options.paidTip?.pdaAuthorization && (!("pdaReceipt" in parsed) || parsed.pdaReceipt!==this.preworkReceipt))
          throw new Error("PDA receipt checkpoint binding differs; no relabeling");
        if(!("recipientConsent" in parsed) || parsed.recipientConsent!==hex(this.precomputeConsent??new Uint8Array()))
          throw new Error("Paid-tip checkpoint authorization binding differs; no legacy relabeling");
        return decoded;
      },
    }) : new CheckpointStore(options.directory);
  }
  static async open(options: NativeClientOptions, minimumContextSlot: bigint = 0n): Promise<NativeMiningClient> {
    if (typeof minimumContextSlot !== "bigint" || minimumContextSlot < 0n || minimumContextSlot > (1n << 64n) - 1n)
      throw new Error("Initial mining read fence must be native u64");
    options = immutableNativeAdmissionOptions(immutableMiningBudgetOptions(options));
    if (options.cleanupMode !== undefined && options.cleanupMode !== "independent"
      && options.cleanupMode !== "atomic-direct-v1")
      throw new Error("Unknown native cleanup mode");
    if (options.cleanupMode === "atomic-direct-v1" && (options.paidTip || options.aggregate))
      throw new Error("Atomic direct cleanup supports only direct zero-tip journeys");
    if (options.recipient === SYSTEM)
      throw new Error("Native reward recipient must be nonzero");
    if (
      options.boundaryRpcs[0].identity === options.boundaryRpcs[1].identity ||
      options.boundaryRpcs[0].rpc === options.boundaryRpcs[1].rpc
    )
      throw new Error(
        "Distinct boundary provider identities and transports required",
      );
    if(options.paidTip) {
      const plan=options.paidTip;
      if(typeof plan.amount!=="bigint" || plan.amount<=0n || plan.amount>(1n<<64n)-1n)
        throw new Error("Paid tip must be positive native u64 units");
      if(plan.pdaAuthorization && (!isOffCurveAddress(options.recipient) || plan.detachedConsent))
        throw new Error("PDA worker requires off-curve runtime authorization, not a key signature");
      if(options.recipient!==options.signer.address && !plan.detachedConsent && !plan.pdaAuthorization)
        throw new Error("Paid client requires actual recipient self-signing or detached consent; PDA adapter recovery remains separate");
      if(plan.detachedConsent && plan.detachedConsent.length!==64)
        throw new Error("Detached recipient consent must be an actual64-byte signature");
      if(plan.payee!==null)address(plan.payee);
      options=Object.freeze({...options,paidTip:Object.freeze({...plan,
        ...(plan.pdaAuthorization?{pdaAuthorization:Object.freeze({...plan.pdaAuthorization})}:{}),
        ...(plan.detachedConsent?{detachedConsent:Uint8Array.from(plan.detachedConsent)}:{})})});
    }
    if(options.aggregate) {
      if(options.paidTip?.pdaAuthorization && !options.paidTip.pdaAuthorization.rootAdmissionInstruction)
        throw new Error("PDA aggregate requires actual root admission controller before work");
      options=Object.freeze({...options,aggregate:copyNativeAggregatePlanV1(options.aggregate)});
    }
    const admission = options.deploymentAdmission ? await readNativeDeploymentV1({ ...options,
      deploymentAdmission: options.deploymentAdmission }, minimumContextSlot) : undefined;
    if (admission) minimumContextSlot = admission.minimumContextSlot;
    const client = new NativeMiningClient(options, minimumContextSlot);
    let config: Currency;
    let epoch: Epoch;
    if (admission) {
      if (!admission.epoch) throw new Error("Admitted mining epoch is missing");
      config = admission.currency; epoch = admission.epoch; client.admittedEpochHash = immutableEpochHash(admission.epoch);
    } else if (minimumContextSlot > 0n) {
      const currencyRead = await client.program.account.nativeCurrency.fetchAndContext(options.currency,
        { commitment: "finalized", minContextSlot: minimumContextSlot });
      if (currencyRead.context.slot < minimumContextSlot) throw new Error("Initial currency reader did not meet handed-off fence");
      const epochRead = await client.program.account.nativeEpoch.fetchAndContext(options.epoch,
        { commitment: "finalized", minContextSlot: currencyRead.context.slot });
      if (epochRead.context.slot < currencyRead.context.slot) throw new Error("Initial epoch reader did not meet handed-off fence");
      config = currencyRead.account.data; epoch = epochRead.account.data;
    } else {
      config = await client.currency(); epoch = await client.epoch();
    }
    if (epoch.currency !== options.currency)
      throw new Error("Epoch belongs to another currency");
    const genesis = await options.rpc.getGenesisHash().send();
    if (
      hex(new Uint8Array(getBase58Encoder().encode(genesis))) !==
      hex(new Uint8Array(config.genesis))
    )
      throw new Error(
        "Actual RPC genesis differs from immutable currency domain",
      );
    if(client.paidTip && !client.paidTip.pdaAuthorization) {
      const plan=client.paidTip;
      if(plan.amount>config.epochBudget)throw new Error("Tip exceeds immutable deployment maximum");
      const digest=nativeTipAuthorizationHashV1({genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,
        currency:options.currency,epoch:options.epoch,number:epoch.number,recipient:options.recipient},plan.amount,plan.payee);
      let signature:Uint8Array|undefined=plan.detachedConsent;
      if(!signature) {
        if(options.signer.address!==options.recipient || !isMessagePartialSigner(options.signer))
          throw new Error("Positive native work requires recipient exact-terms message authorization before computation");
        try {
          const signed=await options.signer.signMessages([createSignableMessage(Uint8Array.from(digest))]);
          signature=signed[0]?.[options.recipient];
        }catch(error){
          throw error instanceof Error?error:new Error(`Recipient consent signing failed: ${String(error)}`);
        }
      }
      if(!signature)throw new Error("Recipient consent signature is missing");
      // Wallet-owned buffers never become verification inputs or stored state.
      const verifiedSignature=Uint8Array.from(signature);
      assertIsSignatureBytes(verifiedSignature);
      if(!await verifySignature(await getPublicKeyFromAddress(options.recipient),verifiedSignature,digest))
        throw new Error("Invalid recipient consent for exact native domain and terms");
      client.precomputeConsent=verifiedSignature;
    }
    const immutable = Object.fromEntries(
      Object.entries(config).filter(
        ([key]) =>
          ![
            "minedTotal",
            "latestEpoch",
            "seededCount",
            "lastSeededEpoch",
          ].includes(key),
      ),
    );
    client.genesis = genesis;
    if(client.paidTip?.pdaAuthorization)client.preworkReceipt=await deriveNativePdaWorkConsentV1(PROGRAM,options.currency,options.epoch,options.recipient);
    const binding = createHash("sha256")
      .update(
        JSON.stringify(
          {
            program: PROGRAM,
            currency: options.currency,
            epoch: options.epoch,
            recipient: options.recipient,
            payer: options.signer.address,
            ...(client.#miningBudget ? { miningBudgetV1: client.#miningBudget } : {}),
            ...(options.deploymentAdmission ? { deploymentAdmission: options.deploymentAdmission } : {}),
            ...(client.#aggregatePlan?{aggregate:nativeAggregateBindingV1(client.#aggregatePlan)}:{}),
            genesis,
            ...(client.preworkReceipt?{pdaReceipt:client.preworkReceipt}:{}),
            configuration: immutable,
            epochSeed: epoch.seed,
            epochNumber: epoch.number,
            ...(client.precomputeConsent?{precomputeAuthorization:hex(client.precomputeConsent)}:{}),
            ...(options.paidTip?{paidTip:{kind:options.paidTip.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1",controller:options.paidTip.pdaAuthorization?.controller,amount:options.paidTip.amount,
              payee:options.paidTip.payee,detachedConsent:options.paidTip.detachedConsent?hex(options.paidTip.detachedConsent):null}}:{}),
          },
          (_, value: unknown) =>
            typeof value === "bigint" ? value.toString() : value,
        ),
      )
      .digest("hex");
    // Only immutable fields enter the binding. Operational counters must not
    // invalidate a restart after another miner admitted or collected a claim.
    client.checkpoint = await client.store.load(binding);
    return client;
  }
  private aggregate() {
    const plan=this.#aggregatePlan;
    if(!plan || !this.state().commitment)throw new Error("Missing aggregate commitment plan");
    return prepareNativeAggregateV1(plan,raw(this.state().commitment!));
  }
  private async aggregatePath(config:Currency,epoch:Epoch,verification:Address) {
    const plan=this.#aggregatePlan, state=this.state();
    if(!plan || !state.transcript)throw new Error("Missing aggregate transcript");
    const prepared=this.aggregate();
    const root=await deriveNativeRootV1(PROGRAM,this.options.epoch,prepared.value);
    const domain={genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,currency:this.options.currency,
      epoch:this.options.epoch,number:epoch.number,recipient:this.options.recipient};
    const binding=nativeRootPathBindingV1(domain,verification,raw(state.transcript),root,prepared.value,
      this.options.signer.address,plan.position,prepared.siblings,this.paidTip?.amount??0n,this.paidTip?.payee??null);
    return {...prepared,...binding,root,domain,membership:await deriveNativeRootPathV1(PROGRAM,verification,this.options.signer.address,binding.binding)};
  }
  private async requirePdaWorkConsent(config:Currency,epoch:Epoch):Promise<void> {
    const plan=this.paidTip;
    if(!plan?.pdaAuthorization)throw new Error("Missing PDA authorization mode");
    const receipt=await deriveNativePdaWorkConsentV1(PROGRAM,this.options.currency,this.options.epoch,this.options.recipient);
    const previous=BigInt(this.state().minimumContextSlot??"0");
    const read=await this.program.account.nativePdaWorkConsent.fetchNullableAndContext(receipt,{commitment:"finalized",minContextSlot:previous});
    if(!read.account.exists)throw new Error("Finalized PDA pre-work consent is absent");
    let fence=read.context.slot>previous?read.context.slot:previous;
    const epochRead=await this.program.account.nativeEpoch.fetchAndContext(this.options.epoch,{commitment:"finalized",minContextSlot:fence});
    if(epochRead.context.slot>fence)fence=epochRead.context.slot;
    const configRead=await this.program.account.nativeCurrency.fetchAndContext(this.options.currency,{commitment:"finalized",minContextSlot:fence});
    if(configRead.context.slot>fence)fence=configRead.context.slot;
    const stored=read.account.data,finalEpoch=epochRead.account.data,finalConfig=configRead.account.data;
    const digest=nativeTipAuthorizationHashV1({genesis:new Uint8Array(finalConfig.genesis),miningProgram:PROGRAM,
      currency:this.options.currency,epoch:this.options.epoch,number:finalEpoch.number,recipient:this.options.recipient},plan.amount,plan.payee);
    if(stored.currency!==this.options.currency || stored.epoch!==this.options.epoch || stored.recipient!==this.options.recipient
      || stored.controller!==plan.pdaAuthorization.controller || stored.rentRecipient!==this.options.signer.address
      || stored.number!==finalEpoch.number || stored.proofDeadline!==finalEpoch.proofDeadline
      || hex(new Uint8Array(stored.seed))!==hex(new Uint8Array(finalEpoch.seed))
      || hex(new Uint8Array(stored.authorization))!==hex(digest)
      || stored.createdTime>=finalEpoch.commitDeadline || stored.createdSlot>read.context.slot
      || plan.amount>finalConfig.epochBudget || finalEpoch.currency!==this.options.currency
      || hex(new Uint8Array(finalEpoch.seed))!==hex(new Uint8Array(epoch.seed))
      || hex(new Uint8Array(finalConfig.genesis))!==hex(new Uint8Array(config.genesis)))
      throw new Error("Finalized PDA pre-work consent domain/terms differ");
    this.state().minimumContextSlot=fence.toString();
    await this.store.save(this.state());
  }
  private async submitPdaRootAdmission(config:Currency,_epoch:Epoch,accounts:NativePdaRootTipAccountsV1):Promise<ClientState> {
    return this.submitPdaAdmission(config,{...accounts,commitment:accounts.membership},accounts);
  }
  private async submitPdaAdmission(config:Currency,accounts:import("./pda-tip-v1.js").NativePdaTipAccountsV1,rootAccounts?:NativePdaRootTipAccountsV1):Promise<ClientState> {
    const plan=this.paidTip;
    if(!plan?.pdaAuthorization)throw new Error("Missing actual PDA controller");
    const latest=config.latestEpoch===0n?PROGRAM:await this.pda("native-epoch",addrBytes(this.options.currency),new Uint8Array(getU64Encoder().encode(config.latestEpoch)));
    const check=this.program.instruction.checkEpochAdvance({accounts:{currency:this.options.currency,latestEpoch:latest,slotHashes:SLOT_HASHES}});
    const adapter=rootAccounts?plan.pdaAuthorization.rootAdmissionInstruction:undefined;
    if(rootAccounts && !adapter)throw new Error("PDA aggregate requires its actual root admission controller adapter");
    const controller=rootAccounts?adapter!(rootAccounts,plan.amount,plan.payee):plan.pdaAuthorization.admissionInstruction(accounts,plan.amount,plan.payee);
    if(controller.programAddress!==plan.pdaAuthorization.controller)throw new Error("PDA controller differs from immutable plan");
    const epoch=await this.epoch();
    const domain={genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,
      currency:this.options.currency,epoch:this.options.epoch,number:epoch.number,recipient:this.options.recipient};
    const bundle=rootAccounts?buildNativePdaRootTipHandoffV1(this.program,domain,plan.amount,plan.payee,config.epochBudget,rootAccounts,controller,check,latest)
      :buildNativePdaTipHandoffV1(this.program,domain,plan.amount,plan.payee,config.epochBudget,accounts,controller,check,latest);
    const tx=await this.miningTransactions("admit");
    try { return await tx.submitInstructions("admit",bundle)==="finalized"?"submitted":"pending"; }
    catch(error) {
      if(!(error instanceof SimulationRefused) || !error.instructionCustomError(2,6017))throw error instanceof Error?error:new Error(String(error));
      // Standalone advancement is independently valid. Finalize it before
      // rebuilding the controller's exact future-admission account bindings.
      const last=config.lastSeededEpoch===0n || config.lastSeededEpoch===config.latestEpoch?PROGRAM:
        await this.pda("native-epoch",addrBytes(this.options.currency),new Uint8Array(getU64Encoder().encode(config.lastSeededEpoch)));
      const next=await this.pda("native-epoch",addrBytes(this.options.currency),new Uint8Array(getU64Encoder().encode(config.latestEpoch+1n)));
      const advance=this.program.instruction.advanceEpoch({accounts:{payer:this.options.signer.address,currency:this.options.currency,
        latestEpoch:latest,nextEpoch:next,lastSeededEpoch:last,slotHashes:SLOT_HASHES,miningProgram:PROGRAM,systemProgram:SYSTEM}});
      return await tx.submitInstructions("pda-admit-advance",[advance])==="finalized"?"submitted":"pending";
    }
  }
  private async currency(): Promise<Currency> {
    const currency = (await this.program.account.nativeCurrency.fetch(this.options.currency, this.readOptions())).data;
    if (this.options.deploymentAdmission && nativeDeploymentCurrencyHashV1(currency)
      !== this.options.deploymentAdmission.immutableCurrencySha256)
      throw new Error("Deployment admission subsequent currency configuration differs");
    return currency;
  }
  private async epoch(): Promise<Epoch> {
    const epoch = (await this.program.account.nativeEpoch.fetch(this.options.epoch, this.readOptions())).data;
    if (this.admittedEpochHash && immutableEpochHash(epoch) !== this.admittedEpochHash)
      throw new Error("Deployment admission subsequent epoch configuration differs");
    return epoch;
  }
  private state(): JourneyCheckpoint {
    if (!this.checkpoint) throw new Error("Client not initialized");
    return this.checkpoint;
  }
  private readOptions(commitment: "confirmed" | "finalized" = "confirmed") {
    return {
      commitment,
      minContextSlot: BigInt(this.checkpoint?.minimumContextSlot ?? "0") > this.initialReadFence
        ? BigInt(this.checkpoint?.minimumContextSlot ?? "0") : this.initialReadFence,
    };
  }
  private async pda(
    label: string,
    ...seeds: Array<Uint8Array>
  ): Promise<Address> {
    return (
      await getProgramDerivedAddress({
        programAddress: PROGRAM,
        seeds: [utf8(label), ...seeds],
      })
    )[0];
  }
  private statement(config: Currency, epoch: Epoch): MiningStatement {
    return {
      genesis: new Uint8Array(config.genesis),
      program: PROGRAM,
      currency: this.options.currency,
      recipient: this.options.recipient,
      modulus: new Uint8Array(config.modulus),
      squarings: config.squarings,
      epoch: epoch.number,
      seed: new Uint8Array(epoch.seed),
      ...(this.paidTip?{paidTip:{...this.paidTip,budget:config.epochBudget}}:{}),
    };
  }
  /** Potential fixed-program allocations, not a claim of rent actually charged.
   * Existing accounts/refunds are deliberately not credited before execution. */
  private async miningRent(action: string, advance: boolean): Promise<bigint> {
    const sizes: Array<number> = [];
    if (advance) sizes.push(this.program.account.nativeEpoch.size);
    if (action === "commit") sizes.push(this.#aggregatePlan
      ? this.program.account.nativeRoot.size : this.program.account.nativeCommitment.size);
    else if (action === "begin") sizes.push(this.program.account.nativeVerification.size);
    else if (action === "root-path-begin") sizes.push(this.program.account.nativeRootPath.size);
    else if (action === "admit") {
      sizes.push(this.program.account.nativeClaim.size);
      if (this.paidTip) sizes.push(this.program.account.nativeTip.size);
    } else if (action === "collect") {
      const config = await this.currency(), floor = BigInt(this.state().minimumContextSlot ?? "0");
      const mint = await this.options.rpc.getAccountInfo(config.mint,
        { encoding: "base64", commitment: "finalized", minContextSlot: floor }).send();
      if (mint.context.slot < floor || !mint.value || mint.value.executable
        || mint.value.space !== BigInt(getMintSize()) || mint.value.data[1] !== "base64"
        || getBase64Encoder().encode(mint.value.data[0]).length !== getMintSize())
        throw new Error("Budgeted collection requires a finalized fixed-layout Gate mint");
      const classic = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
      const extensions = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
      if (mint.value.owner !== classic && mint.value.owner !== extensions)
        throw new Error("Budgeted collection token program is unsupported");
      // Pinned ATA8 requests ImmutableOwner. For a base-layout extensions mint:
      // base token bytes + AccountType byte + u16 type/u16 length + empty payload.
      const size = getTokenSize() + (mint.value.owner === extensions ? 1 + 2 + 2 : 0);
      sizes.push(size);
      if (this.paidTip && (this.paidTip.payee ?? this.options.signer.address) !== this.options.recipient)
        sizes.push(size);
      this.state().minimumContextSlot = mint.context.slot.toString();
    } else if (!/^(upload|advance|root-path):(0|[1-9][0-9]*)$/.test(action)
      && !["close-direct-v1", "close-progress", "close-claim", "close-commitment", "close-tip",
        "close-root", "close-root-path"].includes(action))
      throw new Error("Mining allocation budget is unavailable for this action");
    let total = 0n;
    for (const size of sizes) {
      if (!Number.isSafeInteger(size) || size <= 0) throw new Error("Native allocation size is unavailable");
      const rent = await this.options.rpc.getMinimumBalanceForRentExemption(BigInt(size),
        { commitment: "finalized" }).send();
      if (typeof rent !== "bigint" || rent < 0n || rent > (1n << 64n) - 1n)
        throw new Error("Native allocation rent quote is unavailable");
      total += rent;
      if (total > (1n << 64n) - 1n) throw new Error("Native allocation rent exceeds u64");
    }
    if (this.#miningBudget && total > this.#miningBudget.maximumRentLamports)
      throw new Error("Native allocation rent exceeds mining budget");
    return total;
  }
  private async miningTransactions(action: string, advance = false): Promise<DurableTransactions> {
    await this.admitDeployment();
    let budget: NativeSubmissionBudget | undefined;
    if (this.#miningBudget) {
      if (this.paidTip?.pdaAuthorization) throw new Error("Budgeted PDA controller debit is unbounded");
      const state = this.state();
      if (state.pending) {
        const saved: unknown = Reflect.get(state, "miningReservationV1");
        if (typeof saved !== "object" || saved === null || Array.isArray(saved)
          || Object.keys(saved).sort().join(" ") !== "action advance version"
          || !("version" in saved) || saved.version !== 1
          || !("action" in saved) || saved.action !== state.pending.action || saved.action !== action
          || !("advance" in saved) || typeof saved.advance !== "boolean")
          throw new Error("Pending native mining budget reservation differs");
        advance = saved.advance;
      }
      const rent = await this.miningRent(action, advance);
      budget = { maximumFeeLamports: this.#miningBudget.maximumFeeLamports,
        additionalDebitLamports: rent, reserveLamports: this.#miningBudget.reserveLamports };
      // The unchanged helper saves this descriptor atomically WITH its pending
      // signed wire. Unsigned refusal never makes it a durable new submission.
      if (!state.pending) Reflect.set(state, "miningReservationV1", { version: 1, action, advance });
    }
    return new DurableTransactions(this.options.rpc, this.options.signer, this.store,
      this.state(), this.options.maximumPriorityMicroLamports, budget,
      (pending, rpcError) => isStaleEpochPrefixFailureV1(pending.wireBase64, rpcError));
  }
  private async admitDeployment(): Promise<void> {
    if (!this.options.deploymentAdmission) return;
    const admitted = await readNativeDeploymentV1({ ...this.options,
      deploymentAdmission: this.options.deploymentAdmission }, this.readOptions("finalized").minContextSlot);
    if (!admitted.epoch || immutableEpochHash(admitted.epoch) !== this.admittedEpochHash)
      throw new Error("Deployment admission opened immutable epoch anchor differs");
    this.state().minimumContextSlot = admitted.minimumContextSlot.toString();
    await this.store.save(this.state());
  }
  private async admitWorkBudget(action: "commit" | "begin"): Promise<void> {
    const budget = this.#miningBudget;
    if (!budget) return;
    if (this.paidTip?.pdaAuthorization) throw new Error("Budgeted PDA controller debit is unbounded; no work");
    // The commitment/proof bytes do not exist before C work. Reserve the caller's
    // maximum permitted fee, not an invented exact-message quote, for this step.
    const rent = await this.miningRent(action, true);
    const needed = budget.maximumFeeLamports + rent + budget.reserveLamports;
    if (needed > (1n << 64n) - 1n) throw new Error("Mining fee/rent/reserve exceeds u64");
    const floor = BigInt(this.state().minimumContextSlot ?? "0");
    const balance = await this.options.rpc.getBalance(this.options.signer.address,
      { commitment: "finalized", minContextSlot: floor }).send();
    if (balance.context.slot < floor || typeof balance.value !== "bigint" || balance.value > (1n << 64n) - 1n)
      throw new Error("Payer balance is unavailable before work");
    if (balance.value < needed)
      throw new NativeBudgetRefusal("insufficient_funds", "Payer cannot cover mining fee/rent/reserve before work");
    this.state().minimumContextSlot = balance.context.slot.toString();
    await this.store.save(this.state());
  }
  private async submit(
    action: string,
    instruction: Instruction,
    beforePrefix: readonly Instruction[] = [],
  ): Promise<ClientState> {
    const tx = await this.miningTransactions(action);
    const config = await this.currency();
    const latest =
      config.latestEpoch === 0n
        ? PROGRAM
        : await this.pda(
            "native-epoch",
            addrBytes(this.options.currency),
            new Uint8Array(getU64Encoder().encode(config.latestEpoch)),
          );
    const next = await this.pda(
      "native-epoch",
      addrBytes(this.options.currency),
      new Uint8Array(getU64Encoder().encode(config.latestEpoch + 1n)),
    );
    const check = this.program.instruction.checkEpochAdvance({
      accounts: {
        currency: this.options.currency,
        slotHashes: SLOT_HASHES,
        latestEpoch: latest,
      },
    });
    let result;
    try {
      result = await tx.submitInstructions(action, [...beforePrefix,check,instruction]);
    } catch (thrownObject) {
      // In JS it is possible to throw anything. Preserve actual Errors and
      // normalize programmer/RPC mistakes before exposing this API refusal.
      const error =
        thrownObject instanceof Error
          ? thrownObject
          : new Error(`Non-Error thrown: ${String(thrownObject)}`);
      const advanceError = idl.errors.find(
        (entry) => entry.name === "EpochAdvanceRequired",
      );
      // Two compute-budget instructions and optional consent/ATA preparation
      // precede the check; only that exact index can permit a retry.
      // Only that exact unsigned-check refusal permits rebuilding a new probe.
      if (
        !(error instanceof SimulationRefused) ||
        !advanceError ||
        !error.instructionCustomError(2+beforePrefix.length, advanceError.code)
      )
        throw error;
      const last =
        config.lastSeededEpoch === 0n ||
        config.lastSeededEpoch === config.latestEpoch
          ? PROGRAM
          : await this.pda(
              "native-epoch",
              addrBytes(this.options.currency),
              new Uint8Array(getU64Encoder().encode(config.lastSeededEpoch)),
            );
      const advance = this.program.instruction.advanceEpoch({
        accounts: {
          payer: this.options.signer.address,
          currency: this.options.currency,
          slotHashes: SLOT_HASHES,
          latestEpoch: latest,
          nextEpoch: next,
          lastSeededEpoch: last,
          miningProgram: PROGRAM,
          systemProgram: SYSTEM,
        },
      });
      const fallback = this.#miningBudget ? await this.miningTransactions(action, true) : tx;
      result = await fallback.submitInstructions(action, [...beforePrefix,advance,instruction]);
    }
    return result === "finalized" ? "submitted" : "pending";
  }
  private async submitDirectCleanup(
    verification: Address,
    claim: Address,
    epoch: Epoch,
  ): Promise<ClientState | null> {
    const state = this.state();
    if (!state.commitment || !state.transcript) throw new Error("Missing direct cleanup transcript");
    let fence = BigInt(state.minimumContextSlot ?? "0");
    const progressRead = await this.program.account.nativeVerification.fetchNullableAndContext(
      verification, { commitment: "finalized", minContextSlot: fence },
    );
    if (progressRead.context.slot > fence) fence = progressRead.context.slot;
    const claimRead = await this.program.account.nativeClaim.fetchNullableAndContext(
      claim, { commitment: "finalized", minContextSlot: fence },
    );
    if (claimRead.context.slot > fence) fence = claimRead.context.slot;
    const commitment = await this.pda("native-commit", addrBytes(this.options.epoch), raw(state.commitment));
    const commitmentRead = await this.program.account.nativeCommitment.fetchNullableAndContext(
      commitment, { commitment: "finalized", minContextSlot: fence },
    );
    if (commitmentRead.context.slot > fence) fence = commitmentRead.context.slot;
    // A partially cleaned journey resumes through the unchanged independent route.
    if (!progressRead.account.exists || !claimRead.account.exists || !commitmentRead.account.exists) return null;
    const progress = progressRead.account.data;
    const collected = claimRead.account.data;
    const registered = commitmentRead.account.data;
    if (progress.currency !== this.options.currency || progress.epoch !== this.options.epoch
      || progress.recipient !== this.options.recipient || progress.core.authority !== this.options.signer.address
      || progress.rentRecipient !== this.options.signer.address
      || progress.core.verified !== 1n || progress.number !== epoch.number || progress.expires !== epoch.proofDeadline
      || hex(new Uint8Array(progress.seed)) !== hex(new Uint8Array(epoch.seed))
      || hex(new Uint8Array(progress.core.transcript)) !== hex(raw(state.transcript))
      || collected.currency !== this.options.currency || collected.epoch !== this.options.epoch
      || collected.recipient !== this.options.recipient || collected.admitted !== 1n || collected.collected !== 1n
      || collected.expires !== epoch.proofDeadline
      || registered.currency !== this.options.currency || registered.epoch !== this.options.epoch
      || registered.registered !== 1n || registered.expires !== epoch.proofDeadline
      || hex(new Uint8Array(registered.value)) !== hex(raw(state.commitment)))
      throw new Error("Finalized direct cleanup domain or eligibility differs");
    const clock = await fetchSysvarClock(this.options.rpc, { commitment: "finalized", minContextSlot: fence });
    if (clock.unixTimestamp < collected.expires || clock.unixTimestamp < registered.expires) return null;
    if (clock.slot > fence) fence = clock.slot;
    state.minimumContextSlot = fence.toString();
    await this.store.save(state);
    const config = await this.currency();
    const latest = config.latestEpoch === 0n ? PROGRAM : await this.pda(
      "native-epoch", addrBytes(this.options.currency), new Uint8Array(getU64Encoder().encode(config.latestEpoch)),
    );
    const check = this.program.instruction.checkEpochAdvance({ accounts: {
      currency: this.options.currency, latestEpoch: latest, slotHashes: SLOT_HASHES,
    } });
    const closeProgress = this.program.instruction.closeNativeProof({ accounts: {
      currency: this.options.currency, verification, refund: progress.rentRecipient, instructions: INSTRUCTIONS,
    } });
    const closeClaim = this.program.instruction.closeNativeClaim({ accounts: {
      currency: this.options.currency, claim, refund: collected.rentRecipient, instructions: INSTRUCTIONS,
    } });
    const closeCommitment = this.program.instruction.closeNativeCommitment({ accounts: {
      currency: this.options.currency, commitment, refund: registered.rentRecipient, instructions: INSTRUCTIONS,
    } });
    const transactions = await this.miningTransactions("close-direct-v1");
    try {
      // Each original top-level handler retains its own adjacent same-currency check.
      const result = await transactions.submitInstructions("close-direct-v1", [
        check, closeProgress, check, closeClaim, check, closeCommitment,
      ]);
      return result === "finalized" ? "submitted" : "pending";
    } catch (thrownObject) {
      // Only an unsigned simulation refusal can select the old route. Once a
      // wire is signed/journaled, normal pending reconciliation owns its lifetime.
      if (thrownObject instanceof SimulationRefused && !state.pending) return null;
      throw thrownObject instanceof Error ? thrownObject : new Error(`Non-Error thrown: ${String(thrownObject)}`);
    }
  }
  private async finalizedBoundaries(
    epoch: Epoch,
  ): Promise<Array<FinalizedBoundary> | null> {
    const reports: Array<FinalizedBoundary> = [];
    // Both observations query one identical finalized slot; a single configured
    // transport must not be disguised as two independent providers by callers.
    const slots = await Promise.all(
      this.options.boundaryRpcs.map((r) =>
        r.rpc.getSlot(this.readOptions("finalized")).send(),
      ),
    );
    const observedSlot = slots[0] < slots[1] ? slots[0] : slots[1];
    const fence = BigInt(this.state().minimumContextSlot ?? "0");
    const slot = observedSlot > fence ? observedSlot : fence;
    for (const provider of this.options.boundaryRpcs) {
      const rpc = provider.rpc;
      if ((await rpc.getGenesisHash().send()) !== this.genesis)
        throw new Error("Boundary provider belongs to another genesis");
      const clock = await fetchSysvarClock(rpc, {
        commitment: "finalized",
        minContextSlot: slot,
      });
      if (clock.unixTimestamp < epoch.commitDeadline) return null;
      const block = await rpc
        .getBlock(slot, {
          commitment: "finalized",
          transactionDetails: "none",
          rewards: false,
          maxSupportedTransactionVersion: 0,
        })
        .send();
      if (
        !block ||
        block.blockTime === null ||
        block.blockTime < epoch.commitDeadline
      )
        return null;
      reports.push({
        slot,
        hash: `0x${hex(new Uint8Array(getBase58Encoder().encode(block.blockhash)))}`,
        timestamp: block.blockTime,
        finalizedSlot: slot,
      });
    }
    if (
      reports[0].hash !== reports[1].hash ||
      reports[0].timestamp !== reports[1].timestamp
    )
      throw new Error("Finalized boundary providers disagree");
    return reports;
  }
  async tick(): Promise<ClientState> {
    const release = await this.store.lock();
    this.lease = release;
    try {
      return await this.tickLocked();
    } finally {
      delete this.lease;
      await release();
    }
  }
  /** Closes this journey's proof progress account when it is still open (its payer may close
   * it at any time); undefined when there is none. */
  private async closeProofIfOpen(verification: Address): Promise<ClientState | undefined> {
    const progress = await this.program.account.nativeVerification.fetchNullable(verification, this.readOptions());
    if (!progress.exists) return undefined;
    return this.submit("close-progress", this.program.instruction.closeNativeProof({ accounts: {
      instructions: INSTRUCTIONS, currency: this.options.currency, verification, refund: this.options.signer.address } }));
  }
  /** Closes this journey's commitment when it is still open (closable once it expires at the
   * proof deadline); undefined when there is none. */
  private async closeCommitmentIfOpen(commitmentHash: string): Promise<ClientState | undefined> {
    const commitment = await this.pda("native-commit", addrBytes(this.options.epoch), raw(commitmentHash));
    const registered = await this.program.account.nativeCommitment.fetchNullable(commitment, this.readOptions());
    if (!registered.exists) return undefined;
    return this.submit("close-commitment", this.program.instruction.closeNativeCommitment({ accounts: {
      instructions: INSTRUCTIONS, currency: this.options.currency, commitment, refund: registered.data.rentRecipient } }));
  }
  private async tickLocked(): Promise<ClientState> {
    // Reload under the process lock: a restarted or concurrent caller cannot
    // overwrite the last durable transaction prepared by its predecessor.
    this.checkpoint = await this.store.load(this.state().binding);
    const state = this.state();
    if (state.failure)
      throw new Error(`Retained transaction failure: ${state.failure}`);
    if (state.paused === true) return "paused";
    await this.admitDeployment();
    if (this.initialReadFence > BigInt(state.minimumContextSlot ?? "0")) {
      state.minimumContextSlot = this.initialReadFence.toString();
      await this.store.save(state);
    }
    if (state.pending) {
      const tx = await this.miningTransactions(state.pending.action);
      const epoch = await this.epoch();
      const clock = await fetchSysvarClock(
        this.options.rpc,
        this.readOptions(),
      );
      const action = state.pending.action;
      const proofAction =
        action === "begin" ||
        action === "admit" ||
        action.startsWith("upload:") ||
        action.startsWith("advance:") || action.startsWith("root-path");
      const mayResend =
        action === "commit"
          ? clock.unixTimestamp < epoch.commitDeadline
          : proofAction
            ? clock.unixTimestamp < epoch.proofDeadline
            : true;
      await tx.reconcile(mayResend);
      return state.pending ? "pending" : "submitted";
    }
    const config = await this.currency(),
      epoch = await this.epoch();
    const clock = await fetchSysvarClock(this.options.rpc, this.readOptions());
    const claim = await this.pda(
      "native-claim",
      addrBytes(this.options.epoch),
      addrBytes(this.options.recipient),
    );
    const existingClaim = await this.program.account.nativeClaim.fetchNullable(
      claim,
      this.readOptions(),
    );
    if (existingClaim.exists && existingClaim.data.collected === 1n) {
      const finalClaimRead =
        await this.program.account.nativeClaim.fetchNullableAndContext(
          claim,
          this.readOptions("finalized"),
        );
      const finalClaim = finalClaimRead.account;
      if (!finalClaim.exists || finalClaim.data.collected !== 1n)
        return "pending";
      const previous = BigInt(state.minimumContextSlot ?? "0");
      let fence=finalClaimRead.context.slot>previous?finalClaimRead.context.slot:previous;
      if(this.paidTip) {
        if(finalClaim.data.admitted!==2n)throw new Error("Stored paid-tip route differs: direct claim");
        const termsRead=await this.program.account.nativeTip.fetchNullableAndContext(
          await deriveNativeTipV1(claim,PROGRAM),{commitment:"finalized",minContextSlot:fence});
        const terms=termsRead.account;
        if(terms.exists) {
          const plan=this.paidTip;
          if(terms.data.currency!==this.options.currency || terms.data.epoch!==this.options.epoch
            || terms.data.claim!==claim || terms.data.recipient!==this.options.recipient
            || terms.data.tip!==plan.amount || terms.data.paidTo!==(plan.payee??(plan.pdaAuthorization?this.options.recipient:this.options.signer.address))
            || terms.data.settled!==1n)throw new Error("Stored paid-tip route differs from immutable journey");
        } else if(!state.collected) {
          throw new Error("Stored paid-tip route differs: no finalized terms for a fresh journey");
        }
        if(termsRead.context.slot>fence)fence=termsRead.context.slot;
      }
      state.minimumContextSlot=fence.toString();
      state.collected = true;
      await this.store.save(state);
    }
    if (state.collected) {
      if (!this.options.recoverRent) return "collected";
      if (!state.transcript || !state.commitment)
        throw new Error("Missing rent-recovery transcript");
      const verification = await this.pda(
        "native-proof",
        addrBytes(this.options.currency),
        addrBytes(this.options.epoch),
        addrBytes(this.options.signer.address),
        raw(state.transcript),
      );
      if (this.cleanupMode === "atomic-direct-v1") {
        const result = await this.submitDirectCleanup(verification, claim, epoch);
        if (result !== null) return result;
      }
      if(this.#aggregatePlan) {
        const path=await this.aggregatePath(config,epoch,verification);
        const membership=await this.program.account.nativeRootPath.fetchNullable(path.membership,this.readOptions());
        if(membership.exists)return this.submit("close-root-path",this.program.instruction.closeNativeRootPath({accounts:{
          currency:this.options.currency,membership:path.membership,refund:membership.data.authority,instructions:INSTRUCTIONS,
        }}));
      }
      const closedProof = await this.closeProofIfOpen(verification);
      if (closedProof) return closedProof;
      if (this.paidTip) {
        const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
        const terms=await this.program.account.nativeTip.fetchNullable(tipTerms,this.readOptions());
        if(terms.exists)return this.submit("close-tip",this.program.instruction.closeNativeTip({accounts:{
          currency:this.options.currency,tipTerms,refund:terms.data.rentRecipient,instructions:INSTRUCTIONS,
        }}));
      }
      if (existingClaim.exists)
        return this.submit(
          "close-claim",
          this.program.instruction.closeNativeClaim({
            accounts: {
              instructions: INSTRUCTIONS,
              currency: this.options.currency,
              claim,
              refund: existingClaim.data.rentRecipient,
            },
          }),
        );
      if(this.#aggregatePlan) {
        const prepared=this.aggregate();
        const root=await deriveNativeRootV1(PROGRAM,this.options.epoch,prepared.value);
        const registered=await this.program.account.nativeRoot.fetchNullable(root,this.readOptions());
        if(registered.exists)return this.submit("close-root",this.program.instruction.closeNativeRoot({accounts:{
          currency:this.options.currency,root,refund:registered.data.rentRecipient,instructions:INSTRUCTIONS,
        }}));
      } else {
      const closedCommitment = await this.closeCommitmentIfOpen(state.commitment);
      if (closedCommitment) return closedCommitment;
      }
      if(this.paidTip?.pdaAuthorization) {
        const receipt=await deriveNativePdaWorkConsentV1(PROGRAM,this.options.currency,this.options.epoch,this.options.recipient);
        const existing=await this.program.account.nativePdaWorkConsent.fetchNullable(receipt,this.readOptions());
        if(existing.exists) {
          if(clock.unixTimestamp<=existing.data.proofDeadline)return "waiting-finality";
          return this.submit("close-prework",this.program.instruction.closeNativePdaWork({accounts:{
            currency:this.options.currency,receipt,refund:existing.data.rentRecipient,instructions:INSTRUCTIONS,
          }}));
        }
      }
      return "closed";
    }
    if (existingClaim.exists && (existingClaim.data.admitted === 1n || existingClaim.data.admitted === 2n)) {
      if (clock.unixTimestamp < epoch.proofDeadline) return "waiting-finality";
      const mintAccount = await this.options.rpc
        .getAccountInfo(config.mint, {
          encoding: "base64",
          ...this.readOptions(),
        })
        .send();
      if (!mintAccount.value)
        throw new Error("Configured token mint is absent");
      const tokenProgram = mintAccount.value.owner;
      const destination = (
        await getProgramDerivedAddress({
          programAddress: ASSOCIATED,
          seeds: [
            addrBytes(this.options.recipient),
            addrBytes(tokenProgram),
            addrBytes(config.mint),
          ],
        })
      )[0];
      if (existingClaim.data.admitted===2n) {
        const plan=this.paidTip;
        if(!plan)throw new Error("Paid claim requires its exact immutable paid-tip journey");
        const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
        const terms=(await this.program.account.nativeTip.fetch(tipTerms,this.readOptions())).data;
        const paidTo=plan.payee??(plan.pdaAuthorization?this.options.recipient:this.options.signer.address);
        if(terms.currency!==this.options.currency || terms.epoch!==this.options.epoch || terms.claim!==claim
          || terms.tip!==plan.amount || terms.recipient!==this.options.recipient || terms.paidTo!==paidTo)
          throw new Error("Stored paid-tip route differs from immutable journey");
        const ata=async(owner:Address)=>(await getProgramDerivedAddress({programAddress:ASSOCIATED,
          seeds:[addrBytes(owner),addrBytes(tokenProgram),addrBytes(config.mint)]}))[0];
        const payeeDestination=paidTo===this.options.recipient?PROGRAM:await ata(paidTo);
        const preparation=[getCreateAssociatedTokenIdempotentInstruction({payer:this.options.signer,
          ata:destination,owner:this.options.recipient,mint:config.mint,tokenProgram})];
        if(paidTo!==this.options.recipient)preparation.push(getCreateAssociatedTokenIdempotentInstruction({
          payer:this.options.signer,ata:payeeDestination,owner:paidTo,mint:config.mint,tokenProgram}));
        return this.submit("collect",this.program.instruction.collectNativeTip({accounts:{
          payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
          claim,tipTerms,supply:config.supply,tokenGateProgram:TOKEN_GATE,mint:config.mint,
          destination,payeeDestination,tokenProgram,instructions:INSTRUCTIONS,
        }}),preparation);
      }
      if(this.paidTip)throw new Error("Existing direct claim cannot be relabeled as paid");
      return this.submit(
        "collect",
        this.program.instruction.collectNativeClaim({
          accounts: {
            instructions: INSTRUCTIONS,
            payer: this.options.signer.address,
            currency: this.options.currency,
            epoch: this.options.epoch,
            claim,
            mint: config.mint,
            supply: config.supply,
            tokenGateProgram: TOKEN_GATE,
            recipient: this.options.recipient,
            destination,
            tokenProgram,
            associatedTokenProgram: ASSOCIATED,
            systemProgram: SYSTEM,
          },
        }),
      );
    }
    if (clock.unixTimestamp >= epoch.proofDeadline) {
      // The epoch ended before this claim was collected (for example while the worker was
      // stopped): its proof and commitment can never complete, so recover their rent first.
      // Aggregate and paid-tip journeys hold other accounts and keep their own cleanup.
      if (this.options.recoverRent && !this.#aggregatePlan && !this.paidTip) {
        if (state.transcript) {
          const closedProof = await this.closeProofIfOpen(await this.pda("native-proof", addrBytes(this.options.currency),
            addrBytes(this.options.epoch), addrBytes(this.options.signer.address), raw(state.transcript)));
          if (closedProof) return closedProof;
        }
        if (state.commitment) {
          const closedCommitment = await this.closeCommitmentIfOpen(state.commitment);
          if (closedCommitment) return closedCommitment;
        }
      }
      return "expired";
    }
    if (!new Uint8Array(epoch.seed).some(Boolean))
      throw new Error("Native epoch has no immutable seed");
    if(this.paidTip?.pdaAuthorization) await this.requirePdaWorkConsent(config,epoch);
    if (!this.lease)
      throw new Error("Native computation requires its active journey lease");
    const miner = new NativeMiner(
      this.options.minerExecutable,
      join(this.options.directory, "values"),
      this.lease,
      this.options.abortSignal,
    );
    if (!state.commitment) {
      if (clock.unixTimestamp >= epoch.commitDeadline) return "expired";
      await this.admitWorkBudget("commit");
      const computed = await miner.run(this.statement(config, epoch));
      state.commitment = textField(computed.get("result"), "commitment");
      await this.store.save(state);
    }
    const commitment = this.#aggregatePlan
      ? await deriveNativeRootV1(PROGRAM,this.options.epoch,this.aggregate().value)
      : await this.pda("native-commit",addrBytes(this.options.epoch),raw(state.commitment));
    if(this.#aggregatePlan) {
      const prepared=this.aggregate();
      const registered=await this.program.account.nativeRoot.fetchNullable(commitment,this.readOptions());
      if(registered.exists) {
        if(registered.data.currency!==this.options.currency || registered.data.epoch!==this.options.epoch || registered.data.registered!==1n
          || hex(new Uint8Array(registered.data.value))!==hex(prepared.value))throw new Error("Recorded aggregate root differs");
        const settled=await this.program.account.nativeRoot.fetchNullableAndContext(commitment,this.readOptions("finalized"));
        if(!settled.account.exists)return "pending";
        if(settled.account.data.currency!==this.options.currency || settled.account.data.epoch!==this.options.epoch
          || settled.account.data.registered!==1n || hex(new Uint8Array(settled.account.data.value))!==hex(prepared.value))
          throw new Error("Finalized aggregate root differs");
        const previous=BigInt(state.minimumContextSlot??"0");
        state.minimumContextSlot=(settled.context.slot>previous?settled.context.slot:previous).toString();
        await this.store.save(state);
      } else {
        if(clock.unixTimestamp>=epoch.commitDeadline)return "expired";
        const accounts={instructions:INSTRUCTIONS,payer:this.options.signer.address,currency:this.options.currency,
          epoch:this.options.epoch,root:commitment,systemProgram:SYSTEM};
        return this.submit("commit",prepared.commitments
          ?this.program.instruction.recordNativeLeaves(Array.from(prepared.value),prepared.commitments.map(value=>Array.from(value)),{accounts})
          :this.program.instruction.recordNativeRoot(Array.from(prepared.value),{accounts}));
      }
    } else {
    const existingCommit =
      await this.program.account.nativeCommitment.fetchNullable(commitment, {
        ...this.readOptions(),
      });
    if (!existingCommit.exists) {
      if (clock.unixTimestamp >= epoch.commitDeadline) return "expired";
      return this.submit(
        "commit",
        this.program.instruction.recordCommitment(
          Array.from(raw(state.commitment)),
          {
            accounts: {
              instructions: INSTRUCTIONS,
              payer: this.options.signer.address,
              currency: this.options.currency,
              epoch: this.options.epoch,
              commitment,
              systemProgram: SYSTEM,
            },
          },
        ),
      );
    }
    }
    if (clock.unixTimestamp < epoch.commitDeadline) return "committed";
    if (!state.proofData) {
      const boundary = await this.finalizedBoundaries(epoch);
      if (!boundary) return "waiting-boundary";
      await this.admitWorkBudget("begin");
      const rows = await miner.run(
        this.statement(config, epoch),
        boundary,
        epoch.commitDeadline,
      );
      if (textField(rows.get("result"), "commitment") !== state.commitment)
        throw new Error("Native checkpoint commitment differs");
      const little = (value: string, width: number) =>
        Buffer.from(
          value.replace(/^0x/, "").padStart(width * 2, "0"),
          "hex",
        ).reverse();
      const hint = rows.get("prime")?.hint;
      if (
        typeof hint !== "number" ||
        !Number.isSafeInteger(hint) ||
        hint < 0 ||
        hint > 65535
      )
        throw new Error("Invalid native prime hint");
      state.hint = hint;
      const data = concat(
        little(`0x${hex(new Uint8Array(config.modulus))}`, 256),
        little(textField(rows.get("base"), "g"), 256),
        little(textField(rows.get("release"), "y"), 256),
        little(textField(rows.get("proof"), "pi"), 256),
        little(textField(rows.get("prime"), "prime"), 32),
        new Uint8Array(getU64Encoder().encode(config.squarings)),
        new Uint8Array(getU64Encoder().encode(64n)),
        new Uint8Array(config.genesis),
        addrBytes(this.options.currency),
        addrBytes(this.options.recipient),
      );
      if (data.length !== 1168)
        throw new Error("Invalid native proof payload length");
      state.proofData = hex(data);
      const hintBytes = new Uint8Array([hint >> 8, hint & 255]);
      state.transcript = hex(
        keccak_256(
          concat(
            utf8("Coremine-solana-proof-v1"),
            addrBytes(PROGRAM),
            addrBytes(this.options.currency),
            addrBytes(this.options.epoch),
            addrBytes(this.options.recipient),
            hintBytes,
            data,
          ),
        ),
      );
      await this.store.save(state);
    }
    if (state.hint === undefined || !state.transcript)
      throw new Error("Incomplete native proof checkpoint");
    const verification = await this.pda(
      "native-proof",
      addrBytes(this.options.currency),
      addrBytes(this.options.epoch),
      addrBytes(this.options.signer.address),
      raw(state.transcript),
    );
    const current = await this.program.account.nativeVerification.fetchNullable(
      verification,
      this.readOptions(),
    );
    if (!current.exists)
      return this.submit(
        "begin",
        this.program.instruction.beginNativeProof(
          Array.from(raw(state.transcript)),
          this.options.recipient,
          state.hint,
          {
            accounts: {
              instructions: INSTRUCTIONS,
              payer: this.options.signer.address,
              currency: this.options.currency,
              epoch: this.options.epoch,
              verification,
              systemProgram: SYSTEM,
            },
          },
        ),
      );
    if (current.data.core.length < 1168n) {
      const offset = Number(current.data.core.length);
      const data = raw(state.proofData);
      return this.submit(
        `upload:${offset}`,
        this.program.instruction.writeNativeProof(
          BigInt(offset),
          data.slice(offset, offset + 256),
          {
            accounts: {
              instructions: INSTRUCTIONS,
              currency: this.options.currency,
              authority: this.options.signer.address,
              verification,
            },
          },
        ),
      );
    }
    if (current.data.core.verified === 0n)
      return this.submit(
        `advance:${current.data.sequence}`,
        this.program.instruction.advanceNativeProof(current.data.sequence, {
          accounts: {
            instructions: INSTRUCTIONS,
            currency: this.options.currency,
            epoch: this.options.epoch,
            verification,
          },
        }),
      );
    if(this.#aggregatePlan) {
      const path=await this.aggregatePath(config,epoch,verification);
      const membership=await this.program.account.nativeRootPath.fetchNullable(path.membership,this.readOptions());
      if(!membership.exists)return this.submit("root-path-begin",this.program.instruction.beginNativeRootPath(
        Array.from(path.binding),this.#aggregatePlan.position,BigInt(path.siblings.length),Array.from(path.pathHash),
        this.paidTip?.amount??0n,this.paidTip?.payee??null,{accounts:{payer:this.options.signer.address,currency:this.options.currency,
          epoch:this.options.epoch,root:path.root,verification,membership:path.membership,systemProgram:SYSTEM,instructions:INSTRUCTIONS}}));
      const stored=membership.data;
      if(stored.currency!==this.options.currency || stored.epoch!==this.options.epoch || stored.verification!==verification
        || stored.recipient!==this.options.recipient || stored.authority!==this.options.signer.address || stored.root!==path.root
        || hex(new Uint8Array(stored.binding))!==hex(path.binding) || hex(new Uint8Array(stored.pathHash))!==hex(path.pathHash)
        || stored.position!==this.#aggregatePlan.position || stored.length!==BigInt(path.siblings.length)
        || stored.cursor>stored.length || stored.tip!==(this.paidTip?.amount??0n)
        || stored.payeePresent!==(this.paidTip?.payee?1:0) || stored.payee!==(this.paidTip?.payee??SYSTEM))
        throw new Error("Aggregate membership domain/terms/cursor differs");
      if(stored.ready===0) {
        const writes=buildNativeRootPathWritesV1(this.program,{authority:this.options.signer.address,currency:this.options.currency,
          membership:path.membership,instructions:INSTRUCTIONS},path.siblings,Number(stored.cursor));
        if(!writes.length)throw new Error("Incomplete aggregate membership at final cursor");
        return this.submit(`root-path:${stored.cursor}`,writes[0]);
      }
      const accounts={payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
        verification,membership:path.membership,claim,systemProgram:SYSTEM,instructions:INSTRUCTIONS};
      if(this.paidTip?.pdaAuthorization)return this.submitPdaRootAdmission(config,epoch,{...accounts,
        tipTerms:await deriveNativeTipV1(claim,PROGRAM),consent:await deriveNativePdaTipConsentV1(claim,PROGRAM)});
      if(this.paidTip) {
        if(!this.precomputeConsent)throw new Error("Missing actual recipient precompute consent");
        const consent=buildNativeTipConsentV1(this.options.recipient,nativeTipAuthorizationHashV1(path.domain,this.paidTip.amount,this.paidTip.payee),this.precomputeConsent);
        return this.submit("admit",this.program.instruction.admitNativeRootTip(this.paidTip.amount,this.paidTip.payee,
          {accounts:{...accounts,tipTerms:await deriveNativeTipV1(claim,PROGRAM),recipientAuthority:PROGRAM}}),[consent]);
      }
      return this.submit("admit",this.program.instruction.admitNativeRootProof({accounts}));
    }
    if(this.paidTip?.pdaAuthorization) {
      const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
      const consent=await deriveNativePdaTipConsentV1(claim,PROGRAM);
      return this.submitPdaAdmission(config,{payer:this.options.signer.address,currency:this.options.currency,
        epoch:this.options.epoch,verification,commitment,claim,tipTerms,consent});
    }
    if(this.paidTip) {
      const plan=this.paidTip;
      const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
      const placeholder=this.program.instruction.checkEpochAdvance({accounts:{currency:this.options.currency,
        latestEpoch:PROGRAM,slotHashes:SLOT_HASHES}});
      const bundle=buildNativeTipAdmissionInstructionsV1(this.program,{genesis:new Uint8Array(config.genesis),
        miningProgram:PROGRAM,currency:this.options.currency,epoch:this.options.epoch,number:epoch.number,
        recipient:this.options.recipient},plan.amount,plan.payee,config.epochBudget,{
          payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
          verification,commitment,claim,tipTerms,recipientAuthority:null,systemProgram:SYSTEM,instructions:INSTRUCTIONS,
        },placeholder,this.precomputeConsent);
      return this.submit("admit",bundle[bundle.length-1],bundle.slice(0,-2));
    }
    return this.submit(
      "admit",
      this.program.instruction.admitNativeProof({
        accounts: {
          instructions: INSTRUCTIONS,
          payer: this.options.signer.address,
          currency: this.options.currency,
          epoch: this.options.epoch,
          verification,
          commitment,
          claim,
          systemProgram: SYSTEM,
        },
      }),
    );
  }
}

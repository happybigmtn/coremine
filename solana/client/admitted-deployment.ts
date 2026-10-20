// The admitted deployment: one object per run that owns the trusted deployment pins, the RPC
// transports, the verified program code, the re-admission cadence and the run's request count
// (and, optionally, a request budget). Admission reads every distinct endpoint's finalized
// accounts at one slot and requires them to match the pins; between admissions the object
// hands out fenced snapshots (currency, epoch, Clock and any other accounts from one read of
// the primary endpoint, never below the caller's fence), checked against the same pins.
//
// The fence is ADR 0001's monotonic minimum context slot: no snapshot or admission is ever
// served from a bank older than the slot the caller has already observed.
import { createHash } from "node:crypto";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import {
  address,
  getAddressEncoder,
  getBase58Encoder,
  getBase64Encoder,
  getProgramDerivedAddress,
  getU64Encoder,
  isSome,
  type Address,
} from "@solana/kit";
import { getSysvarClockDecoder, type SysvarClock } from "@solana/sysvars";
import { getMintDecoder, getMintSize } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { LEGACY_LOADERS, UPGRADEABLE_LOADER, verifyExecutablePinV1, type NativeExecutablePinV1 } from "./executable-pin.js";
import type { NativeRpc } from "./transactions.js";

export const PROGRAM = address(idl.address);
// Independent token-side authority; must match the admitted gate executable.
export const TOKEN_GATE = address(gateIdl.address);
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const CLASSIC_TOKEN = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const EXTENSIONS_TOKEN = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const CLOCK = address("SysvarC1ock11111111111111111111111111111111");
const SYSVAR = address("Sysvar1111111111111111111111111111111111111");
export type NativeCurrencyV1 = IdlAccounts<Solana>["nativeCurrency"];
export type NativeEpochV1 = IdlAccounts<Solana>["nativeEpoch"];
const addrBytes = (a: Address) => new Uint8Array(getAddressEncoder().encode(a));
const utf8 = (a: string) => new TextEncoder().encode(a);
const hex = (a: Uint8Array) => Buffer.from(a).toString("hex");
const accountHash = (value: Uint8Array) => `0x${createHash("sha256").update(value).digest("hex")}`;
const canonicalJson = (value: unknown) => JSON.stringify(value, (_, item: unknown) =>
  typeof item === "bigint" ? item.toString() : item);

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
/** Rounds of admission snapshots read before differing finalized slots are a disagreement. */
const ADMISSION_SNAPSHOT_ATTEMPTS = 10;
/** Program code accounts (ProgramData of an upgradeable program, the program account of a
 * legacy loader) are hundreds of KB. Once a full read has matched them to the pins, the
 * session reads them sliced to their first bytes and requires those bytes, the owner, the
 * executable flag and the size unchanged; the verified bytes stand in for the rest. Loader v3
 * changes code only by Upgrade, which rewrites ProgramData's deployment slot (and refuses a
 * second deployment in one slot), or by ExtendProgram, which changes the size; a legacy-loader
 * program cannot change. A full read is repeated at least every VERIFIED_CODE_MS, and at once
 * when a sliced read differs. */
const VERIFIED_CODE_MS = 10 * 60_000;
const CODE_SLICE_BYTES = 4096;
/** How long an admission stands for observation-only ticks (no signature, no native work). */
export const DEFAULT_READMIT_INTERVAL_MS = 60_000;
type AccountsRead = Awaited<ReturnType<ReturnType<NativeRpc["getMultipleAccounts"]>["send"]>>;
type ReadAccount = NonNullable<AccountsRead["value"][number]>;

/** The currency's configuration: every field but the four operational counters, which other
 * miners change. Journal bindings and the deployment pin hash this, never the counters. */
export function immutableCurrencyConfigurationV1(currency: NativeCurrencyV1): Record<string, unknown> {
  return Object.fromEntries(Object.entries(currency).filter(([key]) =>
    !["minedTotal", "latestEpoch", "seededCount", "lastSeededEpoch"].includes(key)));
}
export function nativeDeploymentCurrencyHashV1(currency: NativeCurrencyV1): string {
  return accountHash(utf8(canonicalJson(immutableCurrencyConfigurationV1(currency))));
}
/** The epoch's fields that never change once it is seeded (its counters and digest do). */
export function immutableEpochHashV1(epoch: NativeEpochV1): string {
  return accountHash(utf8(canonicalJson(Object.fromEntries(Object.entries(epoch).filter(([key]) =>
    !["count", "collectedCount", "digest"].includes(key))))));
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

/** The closed-epoch predicate (the program's lifecycle::epoch_closed): epoch `number` of a
 * currency is closed when 0 < number <= latest epoch and its canonical PDA holds no Mine-owned
 * NativeEpoch (`epoch` undefined: no account, or one not owned by the Mine or not a NativeEpoch,
 * as lamports sent to the emptied address leave). Every number up to the latest epoch was
 * created, and close_native_epoch is the only thing that removes one. */
export function epochClosedV1(latestEpoch: bigint, number: bigint, epoch: NativeEpochV1 | undefined): boolean {
  return epoch === undefined && number > 0n && number <= latestEpoch;
}
/** A closed epoch must be older than the latest: close_native_epoch never closes the latest
 * epoch, so an absent latest epoch is an inconsistent chain, not a closed epoch. */
function requireConsistentClosure(latestEpoch: bigint, number: bigint): void {
  if (number === latestEpoch)
    throw new Error("The latest native epoch account is absent: an inconsistent or lagging read, not a closed epoch");
}
/** The Mine's NativeEpoch in `account`, or undefined when there is no Mine-owned account (no
 * account, or another owner's, as lamports sent to an emptied address leave). A Mine-owned
 * account that is not a NativeEpoch refuses: the Mine never puts one at an epoch's address. */
function nativeEpochAt(account: ReadAccount | null | undefined): NativeEpochV1 | undefined {
  if (!account || account.owner !== PROGRAM) return undefined;
  return decodeMiningAccountV1<NativeEpochV1>("nativeEpoch", account);
}

/** One read of the chain at a fence: the currency, optionally an epoch, the Clock and any
 * other accounts, all from one bank (one getMultipleAccounts request). */
export interface NativeSnapshotV1 {
  slot: bigint;
  currency: NativeCurrencyV1;
  epoch?: NativeEpochV1;
  /** The requested epoch is closed (epochClosedV1); `epoch` is then absent. */
  epochClosed?: true;
  /** Absent only when the request asked for no Clock. */
  clock?: SysvarClock;
  /** The other requested accounts as read (null when absent). */
  accounts: ReadonlyMap<Address, ReadAccount | null>;
}
export interface NativeSnapshotRequestV1 {
  commitment?: "confirmed" | "finalized";
  epoch?: Address;
  /** The requested epoch's number: when given, a closed epoch is reported (`epochClosed`)
   * instead of refused. */
  epochNumber?: bigint;
  /** The epoch must carry this immutable-field hash (the opened journey's anchor). */
  epochAnchor?: string;
  /** Further accounts to read in the same request. */
  accounts?: ReadonlyArray<Address>;
  /** False: no Clock. */
  clock?: false;
}
// Decoding only: this Program sends nothing.
const miningCoder = new Program<Solana>(idl, { rpc: {} as NativeRpc }).coder;
/** A decoded account of the mining program (by its IDL account name), or undefined when it is
 * absent. */
export function decodeMiningAccountV1<T>(name: string, account: ReadAccount | null | undefined): T | undefined {
  if (!account) return undefined;
  if (account.owner !== PROGRAM || account.data[1] !== "base64")
    throw new Error(`Native ${name} account owner/encoding differs`);
  return miningCoder.accounts.decode<T>(name, Buffer.from(account.data[0], "base64"));
}

/** Reads `keys` in one getMultipleAccounts at `commitment`, from a bank at or above `fence`
 * (the journal's monotonic minimum context slot). */
export async function readFencedAccountsV1(rpc: NativeRpc, keys: ReadonlyArray<Address>,
  commitment: "confirmed" | "finalized", fence: bigint): Promise<{ slot: bigint; value: ReadonlyArray<ReadAccount | null> }> {
  if (typeof fence !== "bigint" || fence < 0n || fence > (1n << 64n) - 1n) throw new Error("Snapshot read fence must be native u64");
  const read = await rpc.getMultipleAccounts([...keys], { commitment, encoding: "base64", minContextSlot: fence }).send();
  if (typeof read.context.slot !== "bigint" || read.context.slot < fence || read.value.length !== keys.length)
    throw new Error("Snapshot reader did not meet the read fence");
  return { slot: read.context.slot, value: read.value };
}

/** Reads a snapshot from `rpc` at or above `fence`. With `pins`, the currency must carry the
 * pinned immutable configuration. Performs exactly one request. */
export async function readNativeSnapshotV1(rpc: NativeRpc, currencyAddress: Address, fence: bigint,
  request: NativeSnapshotRequestV1 = {}, pins?: NativeDeploymentAdmissionV1): Promise<NativeSnapshotV1> {
  const extra = request.accounts ?? [];
  // Each distinct account is read once, whatever roles it was asked for in.
  const keys = [...new Set([currencyAddress, ...(request.clock === false ? [] : [CLOCK]),
    ...(request.epoch ? [request.epoch] : []), ...extra])];
  const read = await readFencedAccountsV1(rpc, keys, request.commitment ?? "finalized", fence);
  const value = (key: Address) => read.value[keys.indexOf(key)] ?? null;
  const currency = decodeMiningAccountV1<NativeCurrencyV1>("nativeCurrency", value(currencyAddress));
  if (!currency) throw new Error("Native currency account is absent");
  if (pins && nativeDeploymentCurrencyHashV1(currency) !== pins.immutableCurrencySha256)
    throw new Error("Deployment admission subsequent currency configuration differs");
  let epoch: NativeEpochV1 | undefined;
  let epochClosed = false;
  if (request.epoch) {
    epoch = nativeEpochAt(value(request.epoch));
    if (!epoch && request.epochNumber !== undefined && epochClosedV1(currency.latestEpoch, request.epochNumber, epoch)) {
      requireConsistentClosure(currency.latestEpoch, request.epochNumber);
      epochClosed = true;
    } else if (!epoch) throw new Error("Native epoch account is absent");
    else if (request.epochAnchor !== undefined && immutableEpochHashV1(epoch) !== request.epochAnchor)
      throw new Error("Deployment admission subsequent epoch configuration differs");
  }
  let clock: SysvarClock | undefined;
  if (request.clock !== false) {
    const clockAccount = value(CLOCK);
    if (!clockAccount || clockAccount.owner !== SYSVAR || clockAccount.data[1] !== "base64")
      throw new Error("Native Clock sysvar is unavailable");
    clock = getSysvarClockDecoder().decode(getBase64Encoder().encode(clockAccount.data[0]));
    if (clock.slot < fence || clock.unixTimestamp < 0n) throw new Error("Native Clock is outside supported time/fence domain");
  }
  return { slot: read.slot, currency, ...(epoch ? { epoch } : {}), ...(epochClosed ? { epochClosed: true as const } : {}),
    ...(clock ? { clock } : {}),
    accounts: new Map(extra.map((key) => [key, value(key)])) };
}

/** The result of one admission: the agreed finalized slot and its currency (and epoch, or
 * `epochClosed` when the requested epoch is closed). */
export interface NativeAdmissionV1 { slot: bigint; currency: NativeCurrencyV1; epoch?: NativeEpochV1; epochClosed?: true }
export interface NativeAdmittedDeploymentOptionsV1 {
  /** The primary endpoint. It may be one of the boundary endpoints; each transport is read once. */
  rpc: NativeRpc;
  boundaryRpcs: readonly [{ identity: string; rpc: NativeRpc }, { identity: string; rpc: NativeRpc }];
  currency: Address;
  deploymentAdmission: NativeDeploymentAdmissionV1;
  /** How long an admission stands for ticks that only observe; default 60 s. Every signature
   * and every native computation follows an admission made in the same step. */
  readmitIntervalMs?: number;
  /** At most `requests` requests per `intervalMs` through this session's transports; a
   * request beyond it waits. It counts requests as the session sends them; a transport's own
   * busy retries follow the endpoint's Retry-After instead. Absent: unpaced. */
  requestBudget?: { requests: number; intervalMs: number };
  /** Ends a request waiting for the budget (a stop). */
  signal?: AbortSignal;
}

export class NativeAdmittedDeploymentV1 {
  readonly pins: NativeDeploymentAdmissionV1;
  readonly currency: Address;
  /** The session's transports: every request through them is counted (and paced). */
  readonly rpc: NativeRpc;
  readonly boundaryRpcs: readonly [{ identity: string; rpc: NativeRpc }, { identity: string; rpc: NativeRpc }];
  readonly readmitIntervalMs: number;
  readonly #budget?: { requests: number; intervalMs: number };
  readonly #endpoints: ReadonlyArray<NativeRpc>;
  readonly #signal?: AbortSignal;
  /** The highest finalized slot this session has admitted or read: no later admission or
   * snapshot is served from an older bank. */
  #fence = 0n;
  #requests = 0;
  #sent: Array<number> = [];
  #verifiedCode?: { at: number; accounts: Map<Address, ReadAccount> };
  #admittedAt?: number;

  private constructor(options: NativeAdmittedDeploymentOptionsV1) {
    const providers = options.boundaryRpcs;
    if (!providers || providers.length !== 2 || providers[0].identity === providers[1].identity
      || providers[0].rpc === providers[1].rpc)
      throw new Error("Deployment admission requires distinct boundary identities and transports");
    this.pins = copyNativeDeploymentAdmissionV1(options.deploymentAdmission);
    if (this.pins.currency !== options.currency) throw new Error("Deployment admission currency pin differs");
    this.currency = options.currency;
    const interval = options.readmitIntervalMs ?? DEFAULT_READMIT_INTERVAL_MS;
    if (!Number.isSafeInteger(interval) || interval < 0) throw new Error("Re-admission interval must be nonnegative milliseconds");
    this.readmitIntervalMs = interval;
    const budget = options.requestBudget;
    if (budget && (!Number.isSafeInteger(budget.requests) || budget.requests < 1
      || !Number.isSafeInteger(budget.intervalMs) || budget.intervalMs < 1))
      throw new Error("Request budget must be positive requests per positive milliseconds");
    if (budget) this.#budget = { requests: budget.requests, intervalMs: budget.intervalMs };
    if (options.signal) this.#signal = options.signal;
    // One metered wrapper per distinct transport, so a primary that is also a boundary
    // endpoint stays one endpoint.
    const wrapped = new Map<NativeRpc, NativeRpc>();
    const meter = (rpc: NativeRpc) => {
      if (!wrapped.has(rpc)) wrapped.set(rpc, this.#metered(rpc));
      return wrapped.get(rpc)!;
    };
    this.rpc = meter(options.rpc);
    this.boundaryRpcs = [{ identity: providers[0].identity, rpc: meter(providers[0].rpc) },
      { identity: providers[1].identity, rpc: meter(providers[1].rpc) }];
    this.#endpoints = [...new Set([this.rpc, this.boundaryRpcs[0].rpc, this.boundaryRpcs[1].rpc])];
  }
  /** Validates the pins and transports; reads nothing until the first admission. */
  static create(options: NativeAdmittedDeploymentOptionsV1): NativeAdmittedDeploymentV1 {
    return new NativeAdmittedDeploymentV1(options);
  }
  /** Requests sent through this session's transports so far. */
  get requests(): number { return this.#requests; }
  /** When the last admission completed (Date.now()), if any. */
  get admittedAt(): number | undefined { return this.#admittedAt; }
  /** The session's finalized read fence. */
  get fence(): bigint { return this.#fence; }
  #raise(fence: bigint): bigint { return fence > this.#fence ? fence : this.#fence; }

  #metered(rpc: NativeRpc): NativeRpc {
    return new Proxy(rpc, { get: (target, property, receiver) => {
      const method: unknown = Reflect.get(target, property, receiver);
      // Only RPC methods are metered; symbols and Object.prototype functions pass through.
      if (typeof method !== "function" || typeof property !== "string" || property in Object.prototype) return method;
      return (...parameters: Array<unknown>) => {
        const pending = (method as (...items: Array<unknown>) => { send: (options?: unknown) => Promise<unknown> })
          .apply(target, parameters);
        return { ...pending, send: async (options?: unknown) => { await this.#spend(); return pending.send(options); } };
      };
    } });
  }
  async #spend(): Promise<void> {
    this.#requests += 1;
    const budget = this.#budget;
    if (!budget) return;
    for (;;) {
      const now = Date.now();
      this.#sent = this.#sent.filter((at) => now - at < budget.intervalMs);
      if (this.#sent.length < budget.requests) { this.#sent.push(now); return; }
      const signal = this.#signal;
      await new Promise<void>((done, stop) => {
        if (signal?.aborted) { stop(signal.reason); return; }
        const timer = setTimeout(() => { signal?.removeEventListener("abort", aborted); done(); },
          this.#sent[0]! + budget.intervalMs - now);
        const aborted = () => { clearTimeout(timer); stop(signal!.reason); };
        signal?.addEventListener("abort", aborted, { once: true });
      });
    }
  }

  /** Whether the cadence asks for an admission now: none yet, or the last one is older than
   * the re-admission interval. */
  get admissionDue(): boolean {
    return this.#admittedAt === undefined || Date.now() - this.#admittedAt >= this.readmitIntervalMs;
  }

  /** Reads every distinct endpoint's finalized deployment accounts (and `epoch`) at one slot
   * at or above `fence` and requires them to agree and to match the pins. */
  async admit(fence: bigint = 0n, options: { epoch?: Address; epochNumber?: bigint; requireSeed?: boolean } = {}): Promise<NativeAdmissionV1> {
    if (typeof fence !== "bigint" || fence < 0n || fence > (1n << 64n) - 1n)
      throw new Error("Deployment admission read fence must be native u64");
    fence = this.#raise(fence);
    const pins = this.pins, requireSeed = options.requireSeed ?? true;
    const [supply, supplyBump] = await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
      seeds: [utf8("native-supply"), addrBytes(pins.currency)] });
    const programs: Array<readonly [Address, NativeExecutablePinV1]> = [
      [PROGRAM, pins.programs.mining], [TOKEN_GATE, pins.programs.gate],
      [pins.tokenProgram, pins.programs.token], [ASSOCIATED, pins.programs.associated],
    ];
    const accounts = [...programs.flatMap(([program, pin]) => [program, ...(pin.programData ? [pin.programData.address] : [])]),
      pins.currency, pins.mint, supply, ...(options.epoch ? [options.epoch] : [])];
    if (new Set(accounts).size !== accounts.length) throw new Error("Deployment admission account identities alias");
    const codeAccounts = new Set(programs.map(([program, pin]) => pin.programData ? pin.programData.address : program));
    let known = this.#verifiedCode !== undefined && Date.now() - this.#verifiedCode.at < VERIFIED_CODE_MS
      ? this.#verifiedCode : undefined;
    /** One endpoint's finalized accounts; sliced code accounts are replaced by their verified
     * bytes when everything the slice shows is unchanged, and otherwise read again in full. */
    const snapshot = async (rpc: NativeRpc): Promise<AccountsRead> => {
      if (await rpc.getGenesisHash().send() !== pins.genesis) throw new Error("Deployment admission RPC genesis differs");
      const verified = known;
      const slice = verified ? { dataSlice: { offset: 0, length: CODE_SLICE_BYTES } } : {};
      const read = await rpc.getMultipleAccounts(accounts,
        { commitment: "finalized", encoding: "base64", minContextSlot: fence, ...slice }).send();
      // Only a requested epoch may be missing (closed, when epochNumber says it may be).
      if (typeof read.context.slot !== "bigint" || read.context.slot < fence || read.context.slot > (1n << 64n) - 1n
        || read.value.length !== accounts.length || read.value.some((item, index) => item === null
          && !(options.epochNumber !== undefined && accounts[index] === options.epoch)))
        throw new Error("Deployment admission finalized account or context is missing/stale");
      if (!verified) return read;
      const value = read.value.map((item, index) => {
        if (item === null) return item; // a closed requested epoch
        const shown = Buffer.from(item.data[0], "base64");
        if (BigInt(shown.length) === item!.space) return item;
        const full = verified.accounts.get(accounts[index]!);
        if (!full || !codeAccounts.has(accounts[index]!) || full.owner !== item!.owner
          || full.executable !== item!.executable || full.space !== item!.space
          || !Buffer.from(full.data[0], "base64").subarray(0, shown.length).equals(shown))
          return undefined;
        return { ...item!, data: full.data };
      });
      if (value.some(item => item === undefined)) {
        // Something the slice shows changed (or a state account outgrew it): read it all again,
        // and let the full comparison against the pins decide.
        this.#verifiedCode = undefined;
        known = undefined;
        return snapshot(rpc);
      }
      return { ...read, value } as AccountsRead;
    };
    // Every endpoint's snapshot must come from one finalized slot. A live cluster finalizes
    // new slots while they are read, so they are read together and reread (a bounded number
    // of times) until their slots agree; identical slots with different accounts never pass.
    let first: AccountsRead;
    for (let attempt = 1; ; attempt++) {
      const [primary, ...observed] = await Promise.all(this.#endpoints.map(snapshot));
      first = primary!;
      if (observed.every(item => item.context.slot === first.context.slot)) {
        if (observed.some(item => canonicalJson(item.value) !== canonicalJson(first.value)))
          throw new Error("Deployment admission finalized snapshots disagree");
        break;
      }
      if (attempt >= ADMISSION_SNAPSHOT_ATTEMPTS)
        throw new Error("Deployment admission finalized snapshots disagree");
    }
    const bank = new Map(accounts.map((key, index) => [key, first.value[index]!]));
    /** An account as the chain holds it; the pin module checks a program's owner and flags. */
    const chainAccount = (key: Address) => {
      const account = bank.get(key);
      if (!account || account.data[1] !== "base64")
        throw new Error("Deployment admission account owner/executable/encoding differs");
      const data = new Uint8Array(getBase64Encoder().encode(account.data[0]));
      if (account.space !== BigInt(data.length)) throw new Error("Deployment admission account layout differs");
      return { owner: account.owner, executable: account.executable, bytes: data };
    };
    const bytes = (key: Address, owner: Address, executable: boolean) => {
      const account = chainAccount(key);
      if (account.owner !== owner || account.executable !== executable)
        throw new Error("Deployment admission account owner/executable/encoding differs");
      return account.bytes;
    };
    for (const [program, pin] of programs)
      await verifyExecutablePinV1(program, pin, { program: chainAccount(program), ...(pin.programData
        ? { programData: { address: pin.programData.address, ...chainAccount(pin.programData.address) } } : {}) },
      first.context.slot);
    // Every code account now matches its pin: this session's later admissions may slice it.
    if (!known) this.#verifiedCode = { at: Date.now(),
      accounts: new Map([...codeAccounts].map((key) => [key, bank.get(key)!])) };
    const mining = new Program<Solana>(idl, { rpc: this.rpc });
    const gate = new Program<CoremineTokenGate>(gateIdl, { rpc: this.rpc });
    const currencyBytes = bytes(pins.currency, PROGRAM, false), supplyBytes = bytes(supply, TOKEN_GATE, false);
    if (currencyBytes.length !== mining.account.nativeCurrency.size || supplyBytes.length !== gate.account.nativeSupply.size)
      throw new Error("Deployment admission native state layout is unsupported");
    const currency = mining.coder.accounts.decode<NativeCurrencyV1>("nativeCurrency", currencyBytes);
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
    let selectedEpoch: NativeEpochV1 | undefined;
    if (options.epoch && options.epochNumber !== undefined
      && epochClosedV1(currency.latestEpoch, options.epochNumber, nativeEpochAt(bank.get(options.epoch)))) {
      requireConsistentClosure(currency.latestEpoch, options.epochNumber);
      this.#admittedAt = Date.now();
      this.#fence = this.#raise(first.context.slot);
      return { slot: first.context.slot, currency, epochClosed: true };
    }
    if (options.epoch) {
      const encoded = bytes(options.epoch, PROGRAM, false);
      if (encoded.length !== mining.account.nativeEpoch.size) throw new Error("Deployment admission epoch layout differs");
      const epoch = mining.coder.accounts.decode<NativeEpochV1>("nativeEpoch", encoded);
      const [canonicalEpoch, epochBump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
        seeds: [utf8("native-epoch"), addrBytes(pins.currency), new Uint8Array(getU64Encoder().encode(epoch.number))] });
      if (epoch.bump !== epochBump || epoch.currency !== pins.currency || epoch.number === 0n || options.epoch !== canonicalEpoch || (requireSeed && !new Uint8Array(epoch.seed).some(Boolean)))
        throw new Error("Deployment admission selected epoch domain/seed differs");
      selectedEpoch = epoch;
    }
    this.#admittedAt = Date.now();
    this.#fence = this.#raise(first.context.slot);
    return { slot: first.context.slot, currency, ...(selectedEpoch ? { epoch: selectedEpoch } : {}) };
  }

  /** A fenced snapshot from the primary endpoint at or above both `fence` and the session's
   * fence, checked against the pins; one request. */
  async snapshot(fence: bigint, request: NativeSnapshotRequestV1 = {}): Promise<NativeSnapshotV1> {
    const view = await readNativeSnapshotV1(this.rpc, this.currency, this.#raise(fence), request, this.pins);
    if ((request.commitment ?? "finalized") === "finalized") this.#fence = this.#raise(view.slot);
    return view;
  }
}

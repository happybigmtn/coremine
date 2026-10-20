// A fake chain for client tests: deployment admission accounts (programs, currency, Gate
// supply, mint, epoch) served over a mocked JSON-RPC transport, with every request logged.
// With `serveChain()` it also serves the Clock and the transaction methods a mining tick uses
// (blockhash, fees, simulation, sending, statuses), so a whole tick runs over it. It answers
// fixed observations; it executes no program.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import { address, createSolanaRpcFromTransport, getAddressEncoder, getProgramDerivedAddress, getBase58Encoder,
  getBase58Decoder, getBase64Encoder, getTransactionDecoder, type Address, type RpcTransport } from "@solana/kit";
import { getSysvarClockEncoder } from "@solana/sysvars";
import { PROGRAM, TOKEN_GATE, nativeDeploymentCurrencyHashV1, type NativeDeploymentAdmissionV1,
  type NativeExecutablePinV1 } from "../client/native-client.js";
import { getMintEncoder } from "@solana-program/token";
import miningIdl from "../idl/coremine.json" with { type: "json" };
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { executablePinFromChainV1, loaderV3AccountsV1 } from "../client/executable-pin.js";

type MockAdmissionAccount = { data: readonly [string, "base64"]; owner: Address; executable: boolean;
  lamports: bigint; space: bigint };
const SYSTEM = address("11111111111111111111111111111111");
const camel = (name: string) => name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());
type IdlType = string | { array: [IdlType, number] } | { defined: { name: string } } | { option: IdlType };
/** An IDL account value with every field zero (addresses: the system program). */
export function blank(name: string): Record<string, unknown> {
  const type = miningIdl.types.find((entry) => entry.name === name)!.type as { fields: Array<{ name: string; type: IdlType }> };
  const value = (item: IdlType): unknown => typeof item === "string" ? item === "pubkey" ? SYSTEM
    : ["u64", "i64", "u128"].includes(item) ? 0n : 0
    : "array" in item ? Array.from({ length: item.array[1] }, () => value(item.array[0]))
      : "defined" in item ? blank(item.defined.name) : null;
  return Object.fromEntries(type.fields.map((field) => [camel(field.name), value(field.type)]));
}
export const admissionHash = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
export const addressBytes = (value: Address) => new Uint8Array(getAddressEncoder().encode(value));
export type AdmissionFixture = Awaited<ReturnType<typeof admissionFixture>>;
export async function admissionFixture(tokenProgram: Address, upgradeable: boolean, codePadding = 0) {
  const loader = address(upgradeable ? "BPFLoaderUpgradeab1e11111111111111111111111" : "BPFLoader2111111111111111111111111111111111");
  const associated = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
  const bank = new Map<Address, MockAdmissionAccount>();
  const singleReadOverrides = new Map<Address, MockAdmissionAccount>();
  const requests: Array<string> = [];
  /** Every request with the endpoint ("a" or "b") it went to. */
  const log: Array<{ provider: string; method: string }> = [];
  // serveChain(): the Clock and the transaction methods of a tick.
  let chain = false;
  const clock = { slot: 64n, epochStartTimestamp: 0n, epoch: 0n, leaderScheduleEpoch: 0n, unixTimestamp: 5n };
  const statuses = new Map<string, unknown>();
  const sent: Array<string> = [];
  let simulate: (wireBase64: string) => unknown = () => null;
  let land: (wireBase64: string, signature: string) => void = () => undefined;
  const CLOCK = address("SysvarC1ock11111111111111111111111111111111");
  const clockAccount = (): MockAdmissionAccount => {
    const data = new Uint8Array(getSysvarClockEncoder().encode(clock as unknown as Parameters<ReturnType<typeof getSysvarClockEncoder>["encode"]>[0]));
    return { owner: address("Sysvar1111111111111111111111111111111111111"), executable: false, lamports: 1n,
      data: [Buffer.from(data).toString("base64"), "base64"], space: BigInt(data.length) };
  };
  const lookup = (account: Address, confirmed: boolean) => chain && account === CLOCK ? clockAccount()
    : (confirmed ? singleReadOverrides.get(account) : undefined) ?? bank.get(account);
  let slot = 64, responses = 0, stale = false, disagree = false, wrongGenesis = false, moves = 0, differing = false;
  // A real endpoint honours dataSlice; this mock does only when asked to, and counts the bytes.
  let honourSlices = false, accountBytes = 0;
  const slices: Array<unknown> = [];
  let mutatePins: (() => void) | undefined;
  const transport = (provider = "a"): RpcTransport => async <TResponse>({ payload }: Parameters<RpcTransport>[0]): Promise<TResponse> => {
    const request = payload as { method: string; id: string; params: Array<unknown> };
    requests.push(request.method);
    log.push({ provider, method: request.method });
    let result: unknown;
    if (request.method === "getGenesisHash") {
      mutatePins?.(); mutatePins = undefined;
      result = wrongGenesis ? TOKEN_GATE : PROGRAM;
    } else if (request.method === "getMultipleAccounts") {
      const [accounts, config] = request.params as [Array<Address>, { encoding: string; commitment?: string; minContextSlot: number;
        dataSlice?: { offset: number; length: number } }];
      slices.push(config.dataSlice);
      assert.equal(config.encoding, "base64");
      // Kit omits finalized when serializing its default. Both forms mean finalized; a
      // confirmed read sees the single-read overrides (state newer than the finalized bank).
      assert.ok(config.commitment === undefined || config.commitment === "finalized" || config.commitment === "confirmed");
      const confirmed = config.commitment === "confirmed";
      assert.ok(config.minContextSlot >= 0);
      responses += 1;
      result = { context: { slot: stale ? 1 : disagree && provider === "b" ? slot + 1 : slot },
        value: accounts.map(account => {
          // Without serveChain() the Clock is withheld: a tick stops at its snapshot, before work.
          let item = account === CLOCK && !chain ? undefined : lookup(account, confirmed);
          if (item && honourSlices && config.dataSlice) {
            const bytes = Buffer.from(item.data[0], "base64")
              .subarray(config.dataSlice.offset, config.dataSlice.offset + config.dataSlice.length);
            item = { ...item, data: [bytes.toString("base64"), "base64"] };
          }
          if (item) accountBytes += Buffer.from(item.data[0], "base64").length;
          return item && differing && provider === "b" && account === mint ? { ...item, lamports: item.lamports + 1n } : item ?? null;
        }) };
      // A live cluster finalizes new slots between the snapshots of one admission.
      if (moves > 0) { moves -= 1; slot += 1; }
    } else if (request.method === "getAccountInfo") {
      if (request.params[0] === CLOCK && !chain) {
        throw new Error("Mock boundary before native work");
      }
      result = { context: { slot }, value: lookup(request.params[0] as Address, true) ?? null };
    } else if (chain && request.method === "getLatestBlockhash") {
      result = { context: { slot }, value: { blockhash: getBase58Decoder().decode(new Uint8Array(32).fill(5)),
        lastValidBlockHeight: 1000 } };
    } else if (chain && request.method === "getRecentPrioritizationFees") {
      result = [];
    } else if (chain && request.method === "simulateTransaction") {
      result = { context: { slot }, value: { err: await simulate(request.params[0] as string), logs: [], unitsConsumed: 1000,
        accounts: null, returnData: null } };
    } else if (chain && request.method === "getFeeForMessage") {
      result = { context: { slot }, value: 5000 };
    } else if (chain && request.method === "getBalance") {
      result = { context: { slot }, value: 10_000_000_000 };
    } else if (chain && request.method === "getMinimumBalanceForRentExemption") {
      result = 1_000_000;
    } else if (chain && request.method === "sendTransaction") {
      const wire = request.params[0] as string;
      sent.push(wire);
      const decoded = getTransactionDecoder().decode(getBase64Encoder().encode(wire));
      result = getBase58Decoder().decode(Object.values(decoded.signatures)[0]!);
      land(wire, result as string);
    } else if (chain && request.method === "getSignatureStatuses") {
      result = { context: { slot }, value: (request.params[0] as Array<string>).map((item) => statuses.get(item) ?? null) };
    } else if (chain && request.method === "getEpochInfo") {
      result = { absoluteSlot: slot, blockHeight: 1, epoch: 0, slotIndex: 0, slotsInEpoch: 432000, transactionCount: null };
    } else if (chain && request.method === "getSlot") {
      result = slot;
    } else throw new Error(`Unexpected admission-only mock method ${request.method}`);
    return { jsonrpc: "2.0", id: request.id, result } as TResponse;
  };
  const rpc = createSolanaRpcFromTransport(transport());
  const boundaryRpcs = [{ identity: "mock-a", rpc },
    { identity: "mock-b", rpc: createSolanaRpcFromTransport(transport("b")) }] as const;
  const program = new Program<Solana>(miningIdl, { rpc });
  const gate = new Program<CoremineTokenGate>(gateIdl, { rpc });
  const identity = new Array<number>(32).fill(2);
  const [currency, currencyBump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [new TextEncoder().encode("native-currency"), addressBytes(TOKEN_GATE), new Uint8Array(identity)] });
  const mint = (await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [new TextEncoder().encode("admission-unit-mint"), addressBytes(currency)] }))[0];
  const [supply, supplyBump] = await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [new TextEncoder().encode("native-supply"), addressBytes(currency)] });
  const [epoch, epochBump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [new TextEncoder().encode("native-epoch"), addressBytes(currency), Uint8Array.from([1,0,0,0,0,0,0,0])] });
  const setAccount = (key: Address, owner: Address, executable: boolean, data: Uint8Array) => {
    bank.set(key, { owner, executable, data: [Buffer.from(data).toString("base64"), "base64"], space: BigInt(data.length), lamports: 1n });
  };
  const pinProgram = async (key: Address): Promise<NativeExecutablePinV1> => {
    // Deliberately tiny synthetic bytes: this only tests observation parsing/hash binding. The
    // pin module writes the loader accounts and computes the pin, so admission checks its output.
    const code = Uint8Array.from([0x7f,0x45,0x4c,0x46,1,2,3,4, ...new Array<number>(codePadding).fill(9)]);
    const accounts = upgradeable ? await loaderV3AccountsV1({ program: key, code, slot: 12n, upgradeAuthority: TOKEN_GATE })
      : { program: { owner: loader, executable: true, bytes: code } };
    if (accounts.programData) setAccount(accounts.programData.address, loader, false, accounts.programData.bytes);
    setAccount(key, loader, true, accounts.program.bytes);
    return (await executablePinFromChainV1(key, accounts, upgradeable ? { code, upgradeAuthority: TOKEN_GATE } : undefined)).pin;
  };
  const programs = { mining: await pinProgram(PROGRAM), gate: await pinProgram(TOKEN_GATE),
    token: await pinProgram(tokenProgram), associated: await pinProgram(associated) };
  const currencyValue: IdlAccounts<Solana>["nativeCurrency"] = {
    founder: TOKEN_GATE, identity, genesis: Array.from(getBase58Encoder().encode(PROGRAM)), mint, supply,
    name: new Array<number>(64).fill(0), symbol: new Array<number>(16).fill(0), modulus: new Array<number>(256).fill(255),
    epochBudget: 5n, eraLength: 1n, squarings: 1000n, workWindow: 10n, proofWindow: 14n,
    earliestStart: 0n, airdropCeiling: 0n, minedLifetime: 8n, minedTotal: 0n,
    latestEpoch: 1n, seededCount: 1n, lastSeededEpoch: 1n, bump: currencyBump, decimals: 6, padding: new Array<number>(6).fill(0),
  };
  const currencyData = new Uint8Array(await program.coder.accounts.encode("nativeCurrency", currencyValue));
  setAccount(currency, PROGRAM, false, currencyData);
  setAccount(supply, TOKEN_GATE, false, new Uint8Array(await gate.coder.accounts.encode("nativeSupply", {
    currency, mint, epochBudget: 5n, workWindow: 10n, eraLength: 1n, earliestStart: 0n,
    airdropCeiling: 0n, minedLifetime: 8n, minedTotal: 0n, decimals: 6, bump: supplyBump, padding: new Array<number>(6).fill(0),
  })));
  const mintData = new Uint8Array(getMintEncoder().encode({ mintAuthority: supply, supply: 0n, decimals: 6,
    isInitialized: true, freezeAuthority: null }));
  setAccount(mint, tokenProgram, false, mintData);
  setAccount(epoch, PROGRAM, false, new Uint8Array(await program.coder.accounts.encode("nativeEpoch", {
    currency, number: 1n, startSlot: 1n, startTime: 1n, commitDeadline: 11n, proofDeadline: 25n,
    budget: 5n, count: 0n, collectedCount: 0n, rentRecipient: PROGRAM,
    seed: new Array<number>(32).fill(1), digest: new Array<number>(32).fill(0),
    previousSeed: new Array<number>(32).fill(0), previousDigest: new Array<number>(32).fill(0), bump: epochBump, padding: new Array<number>(7).fill(0),
  })));
  const pins: NativeDeploymentAdmissionV1 = { version: 1, genesis: PROGRAM, currency, mint, tokenProgram,
    decimals: 6, immutableCurrencySha256: nativeDeploymentCurrencyHashV1(program.coder.accounts.decode<IdlAccounts<Solana>["nativeCurrency"]>("nativeCurrency", currencyData)), programs };
  return { rpc, boundaryRpcs, currency, epoch, mint, supply, pins, bank, singleReadOverrides, requests, program, gate, setAccount,
    options: { rpc, boundaryRpcs, currency, epoch, deploymentAdmission: pins },
    stale: () => { stale = true; }, disagree: () => { disagree = true; },
    moving: (count: number) => { moves = count; }, differing: () => { differing = true; },
    honourSlices: () => { honourSlices = true; }, accountBytes: () => accountBytes, slices,
    wrongGenesis: () => { wrongGenesis = true; }, mutatePins: (callback: () => void) => { mutatePins = callback; },
    log, sent, statuses, clock,
    /** Serves the Clock (at `clock`) and the transaction methods: `simulated` gives (or awaits) a
     * simulation's error, `landed` sees each sent transaction (and may set its status). */
    serveChain: (simulated?: (wireBase64: string) => unknown, landed?: (wireBase64: string, signature: string) => void) => {
      chain = true; if (simulated) simulate = simulated; if (landed) land = landed;
    },
    /** Requests since `mark` (an index into `log`), by method. */
    since: (mark: number) => log.slice(mark).map((entry) => entry.method),
  };
}

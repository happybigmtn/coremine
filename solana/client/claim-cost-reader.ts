import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { Program } from "@anchor-lang/core";
import { address, appendTransactionMessageInstructions, compileTransaction, createTransactionMessage,
  getAddressEncoder, getBase64Decoder, getProgramDerivedAddress, getU64Encoder,
  setTransactionMessageFeePayer, setTransactionMessageLifetimeUsingBlockhash,
  type Address, type TransactionMessageBytesBase64 } from "@solana/kit";
import { fetchSysvarClock } from "@solana/sysvars";
import { getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import { getTokenSize } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { PROGRAM } from "./admitted-deployment.js";
import { NATIVE_PROOF_BYTES, NATIVE_PROOF_UPLOAD_BYTES } from "./native-constants.js";
import type { ClaimCostReader, Network } from "./claim-cost.js";
import type { HelperTerms } from "./cadence.js";
import type { NativeRpc } from "./transactions.js";

const addr = (value: Address) => new Uint8Array(getAddressEncoder().encode(value));
const utf8 = (value: string) => new TextEncoder().encode(value);
export async function claimEpochAddress(currency: Address, number: bigint): Promise<Address> {
  return (await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [utf8("native-epoch"), addr(currency), new Uint8Array(getU64Encoder().encode(number))] }))[0];
}
export async function helperTerms(rpc: NativeRpc, currency: Address, recipient: Address, payer: Address): Promise<HelperTerms | null> {
  const program = new Program<Solana>(idl, { rpc });
  const key = (await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [utf8("native-helper"), addr(currency), addr(recipient), addr(payer)] }))[0];
  const record = await program.account.nativeHelper.fetchNullable(key, { commitment: "confirmed" });
  if (!record.exists) return null;
  const terms = record.data;
  if (terms.currency !== currency || terms.recipient !== recipient || terms.helper !== payer)
    throw new Error("helper registration domain differs");
  return { used: terms.used, maxClaims: terms.maxClaims, expires: terms.expires };
}

/** The production quote reader has no signer and only calls public RPC reads. */
export function createClaimCostReader(options: {
  rpc: NativeRpc; network: Network; currency: Address; recipient: Address; payer?: Address;
  minedEpochs?: () => ReadonlySet<string>; starterFraction?: () => Promise<number>;
}): ClaimCostReader {
  const { rpc } = options;
  const program = new Program<Solana>(idl, { rpc });
  const payer = options.payer ?? options.recipient;
  return {
    network: options.network,
    nowSeconds: async () => (await fetchSysvarClock(rpc, { commitment: "confirmed" })).unixTimestamp,
    lamportsPerSignature: async () => {
      const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "confirmed" }).send();
      const message = compileTransaction(appendTransactionMessageInstructions([
        getSetComputeUnitPriceInstruction({ microLamports: 0n }),
      ], setTransactionMessageLifetimeUsingBlockhash(lifetime,
        setTransactionMessageFeePayer(payer, createTransactionMessage({ version: 0 })))));
      const fee = (await rpc.getFeeForMessage(getBase64Decoder().decode(message.messageBytes) as TransactionMessageBytesBase64,
        { commitment: "confirmed" }).send()).value;
      if (fee === null || fee < 0n) throw new Error("base signature fee unavailable");
      return fee;
    },
    recentPrioritizationFees: async () => (await rpc.getRecentPrioritizationFees([payer, options.currency]).send())
      .map((row) => row.prioritizationFee),
    rentExempt: async (size) => rpc.getMinimumBalanceForRentExemption(BigInt(size)).send(),
    accountSizes: () => ({ commitment: program.account.nativeCommitment.size,
      verification: program.account.nativeVerification.size, claim: program.account.nativeClaim.size, tokenAccount: getTokenSize() }),
    recipientTokenAccountExists: async () => {
      const { data: currency } = await program.account.nativeCurrency.fetch(options.currency, { commitment: "confirmed" });
      const mint = (await rpc.getAccountInfo(currency.mint, { commitment: "confirmed", encoding: "base64" }).send()).value;
      if (!mint) throw new Error("configured mint is absent");
      const ata = (await getProgramDerivedAddress({ programAddress: address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"),
        seeds: [addr(options.recipient), addr(mint.owner), addr(currency.mint)] }))[0];
      return (await rpc.getAccountInfo(ata, { commitment: "confirmed", encoding: "base64" }).send()).value !== null;
    },
    currency: async () => {
      const { data } = await program.account.nativeCurrency.fetch(options.currency, { commitment: "confirmed" });
      return { ...data, symbol: new TextDecoder().decode(new Uint8Array(data.symbol)).replace(/\0.*$/, "") };
    },
    epoch: async (number) => {
      const epoch = await program.account.nativeEpoch.fetchNullable(await claimEpochAddress(options.currency, number), { commitment: "confirmed" });
      return epoch.exists ? { number, count: epoch.data.count, startTime: epoch.data.startTime,
        proofDeadline: epoch.data.proofDeadline, minedByUs: options.minedEpochs?.().has(String(number)) ?? false } : null;
    },
    starterFraction: options.starterFraction ?? (async () => 0),
  };
}

/** Read the selected CU limits from real journals; unknown actions keep the upper bound. */
export async function readClaimJournalProfile(stateRoot: string, journeys: readonly string[]) {
  const uploads = Math.ceil(NATIVE_PROOF_BYTES / NATIVE_PROOF_UPLOAD_BYTES);
  const actions = ["commit", "begin", ...Array.from({ length: uploads }, (_, i) => `upload:${i * NATIVE_PROOF_UPLOAD_BYTES}`),
    "admit", "collect", "close-direct-v1"];
  const limits = new Map<string, number>();
  const minedEpochs = new Set<string>();
  let started = 0, observed = 0;
  for (const journey of journeys.slice(-32)) {
    let starter = false, seen = false, admitted = false;
    for (const file of [join("bootstrap", "epoch-bootstrap-v1.json"), join("mining", "journey.json")]) {
      let journal: unknown;
      try { journal = JSON.parse(await readFile(join(stateRoot, "journeys", journey, file), "utf8")); }
      catch (error) { if (error instanceof Error && "code" in error && error.code === "ENOENT") continue; throw error; }
      if (typeof journal !== "object" || journal === null) throw new Error("invalid cost journal");
      if ("completedActions" in journal && Array.isArray(journal.completedActions)) {
        seen ||= journal.completedActions.length > 0;
        starter ||= journal.completedActions.some((action: unknown) => typeof action === "string" && action.startsWith("epoch-start:"));
        admitted ||= journal.completedActions.includes("admit") || journal.completedActions.includes("collect");
      }
      if ("computeUnitLimits" in journal && typeof journal.computeUnitLimits === "object" && journal.computeUnitLimits !== null) {
        for (const [action, units] of Object.entries(journal.computeUnitLimits))
          if (typeof units === "number" && Number.isSafeInteger(units) && units > 0 && units <= 1_400_000)
            limits.set(action, Math.max(limits.get(action) ?? 0, units));
      }
    }
    if (admitted) {
      let selection: unknown;
      try { selection = JSON.parse(await readFile(join(stateRoot, "journeys", journey, "active-epoch-v1.json"), "utf8")); }
      catch (error) { if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) throw error; }
      if (typeof selection === "object" && selection !== null && "selected" in selection
        && typeof selection.selected === "object" && selection.selected !== null && "number" in selection.selected
        && typeof selection.selected.number === "string" && /^[1-9][0-9]*$/.test(selection.selected.number))
        minedEpochs.add(selection.selected.number);
    }
    if (seen) { observed++; if (starter) started++; }
  }
  return { starterFraction: observed ? started / observed : 0, minedEpochs,
    nonAdvanceComputeUnits: actions.some((action) => limits.has(action)) ? actions.map((action) => limits.get(action) ?? 1_400_000) : undefined };
}

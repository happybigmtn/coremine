import { createHash } from "node:crypto";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import { address, getAddressEncoder, getBase58Encoder, getProgramDerivedAddress,
  type Address, type TransactionSigner } from "@solana/kit";
import { fetchMint } from "@solana-program/token";
import { fetchSysvarClock } from "@solana/sysvars";
import mineIdl from "../idl/coremine.json" with { type: "json" };
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { CheckpointFile, decodeCheckpoint, type JourneyCheckpoint, type JourneyLease } from "./checkpoint.js";
import { DurableTransactions, type NativeRpc } from "./transactions.js";
import { prepareNativeAirdropProofV3, deriveNativeAirdropClaimV3,
  validateAirdropProofCursorV3, buildBeginAirdropProofV3, buildAppendAirdropProofV3,
  buildFinalizeAirdropProofInstructionsV3, buildCloseAirdropProofV3,
  type PreparedAirdropProofV3, type AirdropProofCursorV3 } from "./airdrop-v3.js";

const MINE = address(mineIdl.address), GATE = address(gateIdl.address);
const SYSTEM = address("11111111111111111111111111111111");
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const CLASSIC = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const EXTENSIONS = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const bytes = (value: Address) => getAddressEncoder().encode(value);
const equal = (a: ArrayLike<number>, b: ArrayLike<number>) =>
  a.length === b.length && Array.from(a).every((v, i) => v === b[i]);

export interface AirdropCheckpointV3 extends JourneyCheckpoint { kind: "airdrop-v3" }
export function decodeAirdropCheckpointV3(text: string, binding: string): AirdropCheckpointV3 {
  const parsed: unknown = JSON.parse(text);
  if (typeof parsed !== "object" || parsed === null || !("kind" in parsed)
    || parsed.kind !== "airdrop-v3") throw new Error("Not an airdrop-v3 checkpoint");
  return { ...decodeCheckpoint(text, binding), kind: "airdrop-v3" };
}
function cursor(data: IdlAccounts<CoremineTokenGate>["nativeAirdropProofV3"]): AirdropProofCursorV3 {
  return { ...data, genesis: Uint8Array.from(data.genesis), root: Uint8Array.from(data.root),
    node: Uint8Array.from(data.node), transcript: Uint8Array.from(data.transcript) };
}
export function airdropCheckpointBindingV3(plan: PreparedAirdropProofV3,
  tokenProgram: Address, payer: Address): string {
  return createHash("sha256").update(JSON.stringify({ kind: "airdrop-v3", plan,
    tokenProgram, payer }, (_, v: unknown) => typeof v === "bigint" ? v.toString() : v)).digest("hex");
}
export type AirdropClientStateV3 = "pending" | "submitted" | "complete" | "expired" | "waiting-start" | "waiting-finality";
export interface AirdropClientOptionsV3 {
  rpc: NativeRpc;
  signer: TransactionSigner;
  plan: PreparedAirdropProofV3;
  tokenProgram: Address;
  directory: string;
  maximumPriorityMicroLamports: bigint;
  recoverRent?: boolean;
}

/** One finite step at a time; no timer, RPC listener, worker loop or signer loading. */
export class NativeAirdropClientV3 {
  private readonly mine: Program<Solana>;
  private readonly gate: Program<CoremineTokenGate>;
  private active = false;
  private closed = false;
  private constructor(
    private readonly options: AirdropClientOptionsV3,
    private readonly plan: PreparedAirdropProofV3,
    private readonly store: CheckpointFile<AirdropCheckpointV3>,
    private readonly checkpoint: AirdropCheckpointV3,
    private readonly release: JourneyLease,
  ) {
    this.mine = new Program<Solana>(mineIdl, { rpc: options.rpc });
    this.gate = new Program<CoremineTokenGate>(gateIdl, { rpc: options.rpc });
  }
  static async open(options: AirdropClientOptionsV3): Promise<NativeAirdropClientV3> {
    if (options.tokenProgram !== CLASSIC && options.tokenProgram !== EXTENSIONS)
      throw new Error("Unsupported token program");
    if (options.plan.domain.miningProgram !== MINE || options.plan.domain.tokenGateProgram !== GATE
      || options.plan.authority !== options.signer.address)
      throw new Error("Exact v3 program/proof-authority binding required");
    // Recompute and copy every mutable input; callers cannot change the plan in flight.
    const p = options.plan;
    const plan = await prepareNativeAirdropProofV3(p.domain, p.root, p.airdrop, p.authority,
      p.recipient, p.amount, p.position, p.path);
    if (plan.proof !== p.proof || !equal(plan.transcript, p.transcript))
      throw new Error("Prepared proof identity mismatch");
    const binding = airdropCheckpointBindingV3(plan, options.tokenProgram, options.signer.address);
    const store = new CheckpointFile<AirdropCheckpointV3>(options.directory, {
      filename: "airdrop-v3.json", decode: decodeAirdropCheckpointV3,
      initial: (binding) => ({ kind: "airdrop-v3", version: 1, binding, completedActions: [] }),
    });
    const release = await store.lock();
    try {
      const checkpoint = await store.load(binding);
      const client = new NativeAirdropClientV3({ ...options, plan }, plan, store, checkpoint, release);
      // Loading the durable fence precedes all context-dependent account reads.
      await client.configuration();
      return client;
    } catch (thrownObject) {
      await release();
      // In JS it is possible to throw anything. Preserve actual Errors while
      // normalizing programmer/transport mistakes before exposing the refusal.
      throw thrownObject instanceof Error
        ? thrownObject : new Error(`Non-Error thrown: ${String(thrownObject)}`);
    }
  }
  async close(): Promise<void> {
    if (this.active) throw new Error("Cannot close during an active airdrop step");
    if (this.closed) return;
    this.closed = true;
    await this.release();
  }
  private readOptions(commitment: "confirmed" | "finalized" = "confirmed") {
    return { commitment,
      minContextSlot: BigInt(this.checkpoint.minimumContextSlot ?? "0") };
  }
  private transactions() {
    return new DurableTransactions(this.options.rpc, this.options.signer, this.store,
      this.checkpoint, this.options.maximumPriorityMicroLamports);
  }
  private async retainFinalizedFence(slot: bigint): Promise<void> {
    this.checkpoint.minimumContextSlot = (
      slot > BigInt(this.checkpoint.minimumContextSlot ?? "0")
        ? slot : BigInt(this.checkpoint.minimumContextSlot ?? "0")
    ).toString();
    await this.store.save(this.checkpoint);
  }
  private async configuration(commitment: "confirmed" | "finalized" = "confirmed") {
    const { domain } = this.plan;
    const [currency, config, mint] = await Promise.all([
      this.mine.account.nativeCurrency.fetchAndContext(domain.currency, this.readOptions(commitment)),
      this.gate.account.nativeAirdropV3.fetch(this.plan.airdrop, this.readOptions(commitment)),
      fetchMint(this.options.rpc, domain.mint, this.readOptions(commitment)),
    ]);
    const c = currency.account.data, a = config.data;
    const supply = (await getProgramDerivedAddress({ programAddress: GATE,
      seeds: [new TextEncoder().encode("native-supply"), bytes(domain.currency)] }))[0];
    const actualSupply = await this.gate.account.nativeSupply.fetch(supply, this.readOptions(commitment));
    const s = actualSupply.data;
    const genesis = await this.options.rpc.getGenesisHash().send();
    if (currency.account.programAddress !== MINE || config.programAddress !== GATE
      || actualSupply.programAddress !== GATE || mint.programAddress !== this.options.tokenProgram
      || !equal(getBase58Encoder().encode(genesis), domain.genesis)
      || !equal(c.genesis, domain.genesis) || c.mint !== domain.mint || c.supply !== supply
      || c.decimals !== domain.decimals || a.currency !== domain.currency || a.supply !== supply
      || a.mint !== domain.mint || a.decimals !== domain.decimals || !equal(a.genesis, domain.genesis)
      || !equal(a.root, this.plan.root) || a.ceiling !== c.airdropCeiling
      || s.currency !== domain.currency || s.mint !== domain.mint || s.decimals !== domain.decimals
      || s.airdropCeiling !== a.ceiling || s.epochBudget !== c.epochBudget
      || s.eraLength !== c.eraLength || s.workWindow !== c.workWindow
      || s.earliestStart !== c.earliestStart || s.minedLifetime !== c.minedLifetime
      || mint.data.decimals !== domain.decimals || mint.data.mintAuthority.__option !== "Some"
      || mint.data.mintAuthority.value !== supply)
      throw new Error("Actual immutable currency/Gate/mint/domain configuration differs");
    return { currency: c, airdrop: a, supply, slot: currency.context.slot };
  }
  async tick(): Promise<AirdropClientStateV3> {
    if (this.closed) throw new Error("Airdrop client is closed");
    if (this.active) throw new Error("Airdrop step already active");
    this.active = true;
    try { return await this.tickLocked(); } finally { this.active = false; }
  }
  private async tickLocked(): Promise<AirdropClientStateV3> {
    if (this.checkpoint.pending?.action === "close-proof") {
      // An old confirmed-only client may have persisted an unsafe cleanup wire.
      // Observe its status/expiry without rebroadcasting; saved phases are not
      // evidence that the underlying receipt finalized.
      if (await this.transactions().reconcile(false) === "pending") {
        await this.configuration();
        const claim = await deriveNativeAirdropClaimV3(this.plan.airdrop, this.plan.recipient, GATE);
        const finalized = await this.gate.account.nativeAirdropClaimV3.fetchNullableAndContext(
          claim, this.readOptions("finalized"));
        if (!finalized.account.exists) return "waiting-finality";
        const receipt = finalized.account;
        if (receipt.programAddress !== GATE || receipt.data.airdrop !== this.plan.airdrop
          || receipt.data.recipient !== this.plan.recipient || receipt.data.amount !== this.plan.amount
          || receipt.data.claimed !== 1) throw new Error("Persistent airdrop receipt binding differs");
        await this.retainFinalizedFence(finalized.context.slot);
        await this.configuration();
        if (await this.transactions().reconcile() === "pending") return "pending";
      }
    } else if (this.checkpoint.pending && await this.transactions().reconcile() === "pending") return "pending";
    const config = await this.configuration();
    const claim = await deriveNativeAirdropClaimV3(this.plan.airdrop, this.plan.recipient, GATE);
    const finalizedReceipt = await this.gate.account.nativeAirdropClaimV3.fetchNullableAndContext(
      claim, this.readOptions("finalized"));
    const receipt = finalizedReceipt.account.exists ? finalizedReceipt.account
      : await this.gate.account.nativeAirdropClaimV3.fetchNullable(claim, this.readOptions());
    if (receipt.exists) {
      const r = receipt.data;
      if (receipt.programAddress !== GATE || r.airdrop !== this.plan.airdrop
        || r.recipient !== this.plan.recipient || r.amount !== this.plan.amount || r.claimed !== 1)
        throw new Error("Persistent airdrop receipt binding differs");
      if (!finalizedReceipt.account.exists) return "waiting-finality";
      // An external sponsor or fresh journal has no local pending signature.
      // Persist the finalized account context before any terminal/cleanup action.
      await this.retainFinalizedFence(finalizedReceipt.context.slot);
      await this.configuration();
      const progress = await this.gate.account.nativeAirdropProofV3.fetchNullable(this.plan.proof, this.readOptions());
      if (progress.exists && progress.programAddress !== GATE) throw new Error("Wrong proof owner");
      if (progress.exists && this.options.recoverRent !== false) {
        validateAirdropProofCursorV3(this.plan, cursor(progress.data));
        await this.transactions().submit("close-proof", buildCloseAirdropProofV3(this.gate, this.plan));
        return "submitted";
      }
      return "complete";
    }
    const clock = await fetchSysvarClock(this.options.rpc, this.readOptions());
    if (config.currency.seededCount > config.currency.eraLength) {
      const finalizedConfig = await this.configuration("finalized");
      if (finalizedConfig.currency.seededCount <= finalizedConfig.currency.eraLength)
        return "waiting-finality";
      await this.retainFinalizedFence(finalizedConfig.slot);
      return "expired";
    }
    if (clock.unixTimestamp < config.currency.earliestStart) return "waiting-start";
    const progress = await this.gate.account.nativeAirdropProofV3.fetchNullable(this.plan.proof, this.readOptions());
    if (!progress.exists) {
      await this.transactions().submit("begin-proof", buildBeginAirdropProofV3(this.gate, this.plan));
      return "submitted";
    }
    if (progress.programAddress !== GATE) throw new Error("Wrong proof owner");
    validateAirdropProofCursorV3(this.plan, cursor(progress.data));
    if (progress.data.processed < this.plan.path.length) {
      await this.transactions().submit(`append-${progress.data.processed}`,
        buildAppendAirdropProofV3(this.gate, this.plan, cursor(progress.data)));
    } else {
      const destination = (await getProgramDerivedAddress({ programAddress: ASSOCIATED,
        seeds: [bytes(this.plan.recipient), bytes(this.options.tokenProgram), bytes(this.plan.domain.mint)] }))[0];
      const instructions = buildFinalizeAirdropProofInstructionsV3(this.mine, this.options.signer,
        this.plan, cursor(progress.data), { payer: this.options.signer.address, currency: this.plan.domain.currency,
          supply: config.supply, airdrop: this.plan.airdrop, proof: this.plan.proof, claim,
          mint: this.plan.domain.mint, recipient: this.plan.recipient, destination,
          tokenGateProgram: GATE, tokenProgram: this.options.tokenProgram,
          associatedTokenProgram: ASSOCIATED, systemProgram: SYSTEM });
      await this.transactions().submitInstructions("claim-airdrop", instructions);
    }
    return "submitted";
  }
}

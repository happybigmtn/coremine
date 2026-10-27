import {
  AccountRole,
  appendTransactionMessageInstructions,
  compileTransaction,
  createTransactionMessage,
  createSolanaRpc,
  getBase64EncodedWireTransaction,
  getBase64Decoder,
  getBase64Encoder,
  getTransactionDecoder,
  getSignatureFromTransaction,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  signTransactionWithSigners,
  getSignersFromTransactionMessage,
  isTransactionPartialSigner,
  isTransactionModifyingSigner,
  signature,
  type Base64EncodedWireTransaction,
  type Instruction,
  type TransactionSigner,
  type TransactionPartialSigner,
  type ReadonlyUint8Array,
  type TransactionMessageBytesBase64,
} from "@solana/kit";
import {
  getSetComputeUnitLimitInstruction,
  getSetComputeUnitPriceInstruction,
} from "@solana-program/compute-budget";
import type { CheckpointFile, JourneyCheckpoint, PendingTransaction, TransactionJournal } from "./checkpoint.js";
import { landedRefusalV1, nativeRefusalV1, refusalReactionV1, type NativeRefusalReactionV1,
  type NativeRefusalV1 } from "./refusals.js";

export type NativeRpc = ReturnType<typeof createSolanaRpc>;
/** `expired`: the journaled signature can no longer complete; reread state next. */
export type SubmissionResult = "finalized" | "pending" | "expired";
/** A simulation's refusal: nothing was signed. `refusal` names the failing instruction and
 * its error from the instruction list the transaction compiled; `reaction` is what the caller
 * does about it. */
export class SimulationRefused extends Error {
  readonly refusal?: NativeRefusalV1;
  constructor(
    action: string,
    readonly rpcError: unknown,
    logs: unknown,
    refusal?: NativeRefusalV1,
  ) {
    super(
      `Simulation refused ${action}: ${JSON.stringify({ err: rpcError, ...(refusal ? { refusal } : {}), logs }, (_, value: unknown) => (typeof value === "bigint" ? value.toString() : value))}`,
    );
    if (refusal) this.refusal = refusal;
  }
  get reaction(): NativeRefusalReactionV1 { return refusalReactionV1(this.refusal, "simulated"); }
}

/** Budgeted calls cannot approve a wallet that may rewrite the message before signing. */
export function assertNativeBudgetSigner(signer: TransactionSigner): asserts signer is TransactionPartialSigner {
  if (!isTransactionPartialSigner(signer) || isTransactionModifyingSigner(signer))
    throw new Error("Budgeted native transactions require an immutable partial signer without a modifying interface");
}

/** A budgeted transaction the caller's policy does not allow: its exact fee is above the
 * per-transaction fee cap, or the payer cannot cover it with the refundable rent and reserve.
 * Nothing is signed or sent; an unavailable or stale quote is a plain, retryable error. */
export class NativeBudgetRefusal extends Error {
  constructor(readonly reason: "fee_cap_exceeded" | "insufficient_funds", message: string) {
    super(message);
    this.name = "NativeBudgetRefusal";
  }
}

export interface NativeSubmissionBudget {
  readonly maximumFeeLamports: bigint;
  readonly additionalDebitLamports: bigint;
  readonly reserveLamports: bigint;
}

/** A single durable pending transaction is reconciled before a replacement is signed. */
export class DurableTransactions<State extends TransactionJournal = JourneyCheckpoint> {
  constructor(
    readonly rpc: NativeRpc,
    readonly signer: TransactionSigner,
    readonly store: Pick<CheckpointFile<State>, "save">,
    readonly state: State,
    readonly maximumPriorityMicroLamports: bigint,
    private readonly budget?: NativeSubmissionBudget,
    /** Runs before a new transaction is signed and before a journaled one is sent again (the
     * caller's deployment admission); a refusal there signs and sends nothing. */
    private readonly beforeSend?: () => Promise<void>,
  ) {
    if (maximumPriorityMicroLamports < 0n)
      throw new Error("Priority fee cap must be nonnegative");
    if (budget) {
      assertNativeBudgetSigner(signer);
      if (Object.keys(budget).sort().join(" ") !== "additionalDebitLamports maximumFeeLamports reserveLamports"
        || Object.values(budget).some((value) => typeof value !== "bigint" || value < 0n || value > (1n << 64n) - 1n))
        throw new Error("Submission budget must contain native u64 lamports");
      this.budget = Object.freeze({ ...budget });
    }
  }
  /** Checks a budgeted message against the policy and returns its exact fee quote. */
  private async enforceBudget(messageBytes: ReadonlyUint8Array): Promise<bigint | undefined> {
    if (!this.budget) return undefined;
    assertNativeBudgetSigner(this.signer);
    const config = { commitment: "confirmed" as const,
      minContextSlot: BigInt(this.state.minimumContextSlot ?? "0") };
    // Encode the exact final unsigned message, whose header includes every required
    // signature and whose compute budget includes the selected priority price.
    const encoded = getBase64Decoder().decode(messageBytes) as TransactionMessageBytesBase64;
    const quote = await this.rpc.getFeeForMessage(encoded, config).send();
    if (quote.context.slot < config.minContextSlot || quote.value === null || typeof quote.value !== "bigint" || quote.value < 0n)
      throw new Error("Exact transaction fee is unavailable");
    if (quote.value > this.budget.maximumFeeLamports)
      throw new NativeBudgetRefusal("fee_cap_exceeded", "Exact transaction fee exceeds caller cap");
    const needed = quote.value + this.budget.additionalDebitLamports + this.budget.reserveLamports;
    if (needed > (1n << 64n) - 1n) throw new Error("Fee/rent/reserve requirement exceeds u64");
    const balance = await this.rpc.getBalance(this.signer.address,
      { ...config, minContextSlot: quote.context.slot > config.minContextSlot ? quote.context.slot : config.minContextSlot }).send();
    if (balance.context.slot < quote.context.slot || balance.context.slot < config.minContextSlot
      || typeof balance.value !== "bigint" || balance.value > (1n << 64n) - 1n)
      throw new Error("Payer balance is unavailable for the exact fee, refundable rent and reserve");
    if (balance.value < needed)
      throw new NativeBudgetRefusal("insufficient_funds", "Payer cannot cover exact fee, refundable rent and reserve");
    return quote.value;
  }
  /** A landed transaction paid its fee whether or not its instructions succeeded. */
  private chargeFee(pending: PendingTransaction): void {
    if (pending.feeLamports === undefined) return;
    this.state.feeLamports = (BigInt(this.state.feeLamports ?? "0") + BigInt(pending.feeLamports)).toString();
  }
  /** A landed transaction whose instructions failed: it paid its fee and is counted apart
   * from the completed actions, so the journal accounts for every transaction on chain. */
  private landedFailed(pending: PendingTransaction): void {
    this.chargeFee(pending);
    this.state.failedActions = [...(this.state.failedActions ?? []), pending.action];
  }
  private retainReadFence(slot: bigint): void {
    const previous = BigInt(this.state.minimumContextSlot ?? "0");
    this.state.minimumContextSlot = (
      slot > previous ? slot : previous
    ).toString();
  }
  async reconcile(mayResend = true): Promise<SubmissionResult> {
    const pending = this.state.pending;
    if (!pending) return "finalized";
    const statuses = await this.rpc
      .getSignatureStatuses([signature(pending.signature)], {
        searchTransactionHistory: true,
      })
      .send();
    const observed = statuses.value[0];
    if (observed?.confirmationStatus === "finalized" && observed.err
      && refusalReactionV1(landedRefusalV1(pending.wireBase64, observed.err), "landed") === "reread") {
      // A lost race or a stale epoch prefix: the transaction is atomic, it debited only its fee,
      // and its signature cannot land again. Reread state at its slot before replacing it.
      this.retainReadFence(observed.slot);
      this.landedFailed(pending);
      delete this.state.pending;
      await this.store.save(this.state);
      return "expired";
    }
    if (observed?.confirmationStatus === "finalized" && observed.err) {
      if (this.state.failure === undefined) this.landedFailed(pending);
      this.state.failure = JSON.stringify(observed.err, (_, v: unknown) =>
        typeof v === "bigint" ? v.toString() : v,
      );
      await this.store.save(this.state);
      throw new Error(
        `Transaction ${pending.action} failed: ${this.state.failure}`,
      );
    }
    if (observed?.confirmationStatus === "finalized") {
      this.retainReadFence(observed.slot);
      this.state.completedActions.push(pending.action);
      this.chargeFee(pending);
      delete this.state.pending;
      await this.store.save(this.state);
      return "finalized";
    }
    // One finalized bank supplies both the expiry height and its read fence;
    // separate RPC-pool observations need not refer to the same bank.
    const finalizedBank = await this.rpc
      .getEpochInfo({
        commitment: "finalized",
        minContextSlot: BigInt(this.state.minimumContextSlot ?? "0"),
      })
      .send();
    if (finalizedBank.blockHeight > BigInt(pending.lastValidBlockHeight)) {
      // The status above was read before this bank: the signature may have finalized in
      // between (or that read hit a lagging node). Only a status read after the bank decides
      // that it did not land, so a landed transaction keeps its action and its fee.
      const recheck = await this.rpc.getSignatureStatuses([signature(pending.signature)],
        { searchTransactionHistory: true }).send();
      if (recheck.value[0]?.confirmationStatus === "finalized") return this.reconcile(mayResend);
      // A node behind that bank cannot vouch that the signature did not land: ask again later.
      if (recheck.context.slot < finalizedBank.absoluteSlot) return "pending";
      // No replacement before the old signature is outside its finalized
      // lifetime. The caller must reread authoritative account state next.
      this.retainReadFence(finalizedBank.absoluteSlot);
      delete this.state.pending;
      await this.store.save(this.state);
      return "expired";
    }
    if (!mayResend) return "pending";
    await this.beforeSend?.();
    if (this.budget) await this.enforceBudget(getTransactionDecoder().decode(
      getBase64Encoder().encode(pending.wireBase64)).messageBytes);
    return this.send(pending);
  }
  /** Sends the journaled bytes; any RPC failure leaves them pending for the next status query. */
  private async send(pending: PendingTransaction): Promise<SubmissionResult> {
    try {
      const returned = await this.rpc
        .sendTransaction(pending.wireBase64 as Base64EncodedWireTransaction, {
          encoding: "base64",
          preflightCommitment: "confirmed",
          maxRetries: 0n,
        })
        .send();
      if (returned !== pending.signature)
        throw new Error("RPC returned a different transaction signature");
    } catch (error) {
      // An RPC failure does not establish whether the transaction landed.
      // Keep the exact signed bytes and query its signature on the next tick.
      if (!(error instanceof Error))
        throw new Error(`Non-Error RPC failure: ${String(error)}`);
      return "pending";
    }
    return "pending";
  }
  async submit(
    action: string,
    instruction: Instruction,
    prefix?: Instruction,
  ): Promise<SubmissionResult> {
    return this.submitInstructions(action, prefix ? [prefix, instruction] : [instruction]);
  }
  /** `computeUnitLimit`: the transaction's compute budget (a proof step's envelope); the
   * simulated units must fit it. Otherwise the limit is the simulated units and 10%. */
  async submitInstructions(action: string, instructions: ReadonlyArray<Instruction>,
    options: { computeUnitLimit?: number } = {}): Promise<SubmissionResult> {
    if (this.state.pending) return this.reconcile();
    if (instructions.length === 0) throw new Error("A transaction needs at least one instruction");
    const blockhash = (
      await this.rpc
        .getLatestBlockhash({
          commitment: "confirmed",
          minContextSlot: BigInt(this.state.minimumContextSlot ?? "0"),
        })
        .send()
    ).value;
    const writable = [
      this.signer.address,
      ...instructions
        .flatMap((entry) => entry.accounts ?? [])
        .filter(
          (account) =>
            account.role === AccountRole.WRITABLE ||
            account.role === AccountRole.WRITABLE_SIGNER,
        )
        .map((account) => account.address),
    ];
    const fees = await this.rpc
      .getRecentPrioritizationFees([...new Set(writable)])
      .send();
    const sorted = fees
      .map((row) => row.prioritizationFee)
      .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    const recent = sorted[Math.floor(sorted.length * 0.75)] ?? 0n;
    const priority =
      recent > this.maximumPriorityMicroLamports
        ? this.maximumPriorityMicroLamports
        : recent;
    const message = (limit: number) =>
      appendTransactionMessageInstructions(
        [
          getSetComputeUnitLimitInstruction({ units: limit }),
          getSetComputeUnitPriceInstruction({ microLamports: priority }),
          ...instructions,
        ],
        setTransactionMessageLifetimeUsingBlockhash(
          blockhash,
          setTransactionMessageFeePayerSigner(
            this.signer,
            createTransactionMessage({ version: 0 }),
          ),
        ),
      );
    // RPC simulation receives no broadcastable signatures. Only the final
    // measured-limit transaction is signed, then journaled before submission.
    const probeMessage = message(1_400_000);
    if (this.budget) getSignersFromTransactionMessage(probeMessage).forEach(assertNativeBudgetSigner);
    const probe = compileTransaction(probeMessage);
    const simulation = await this.rpc
      .simulateTransaction(getBase64EncodedWireTransaction(probe), {
        encoding: "base64",
        commitment: "confirmed",
        minContextSlot: BigInt(this.state.minimumContextSlot ?? "0"),
        sigVerify: false,
      })
      .send();
    if (simulation.value.err || simulation.value.unitsConsumed === undefined)
      throw new SimulationRefused(
        action,
        simulation.value.err,
        simulation.value.logs,
        // Named against the probe's own instructions: the compute budget comes first.
        nativeRefusalV1([...probeMessage.instructions], simulation.value.err),
      );
    const measured = Number(simulation.value.unitsConsumed);
    const envelope = options.computeUnitLimit;
    if (envelope !== undefined && (!Number.isSafeInteger(envelope) || envelope < 1 || envelope > 1_400_000))
      throw new Error("Compute envelope must be a positive transaction compute budget");
    if (envelope !== undefined && measured > envelope)
      throw new Error(`Measured ${measured} units exceed the compute envelope of ${envelope}; do not weaken proof work`);
    const limit = envelope ?? Math.ceil(measured * 1.1);
    if (!Number.isSafeInteger(limit) || limit > 1_400_000)
      throw new Error(
        "Measured instruction lacks 10% compute headroom; do not weaken proof work",
      );
    await this.beforeSend?.();
    const finalMessage = message(Math.max(1, limit));
    const compiled = compileTransaction(finalMessage);
    const approved = this.budget ? Uint8Array.from(compiled.messageBytes) : undefined;
    const signers = this.budget ? getSignersFromTransactionMessage(finalMessage).map((signer) => {
      assertNativeBudgetSigner(signer);
      return signer;
    }) : undefined;
    const fee = await this.enforceBudget(approved ?? compiled.messageBytes);
    signers?.forEach(assertNativeBudgetSigner);
    // The budgeted branch signs the exact precompiled transaction, not a new
    // compilation of potentially caller-owned instruction buffers after await.
    const signed = signers
      ? await signTransactionWithSigners(signers, compiled)
      : await signTransactionMessageWithSigners(finalMessage);
    if (approved && (signed.messageBytes.length !== approved.length
      || approved.some((byte, index) => signed.messageBytes[index] !== byte)))
      throw new Error("Signed transaction message differs from its immutable budget approval");
    const wire = getBase64EncodedWireTransaction(signed);
    if (Buffer.from(wire, "base64").length > 1232)
      throw new Error("Signed transaction exceeds packet limit");
    this.state.pending = {
      action,
      computeUnitLimit: Math.max(1, limit),
      signature: getSignatureFromTransaction(signed),
      wireBase64: wire,
      lastValidBlockHeight: blockhash.lastValidBlockHeight.toString(),
      ...(fee === undefined ? {} : { feeLamports: fee.toString() }),
    };
    this.state.computeUnitLimits = { ...this.state.computeUnitLimits, [action]: Math.max(1, limit) };
    await this.store.save(this.state);
    // Just signed and journaled: it has no status yet, its blockhash is fresh and its budget
    // was enforced above, so it is sent at once; later ticks reconcile it.
    return this.send(this.state.pending);
  }
}

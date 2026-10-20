// The cleanup ladder of a mining journey: which of its accounts it closes next, from its kind,
// the accounts it still holds and the clock. One close per transaction, in a fixed order; the
// atomic direct cleanup closes the same accounts in the same order in one transaction.
//
// Each account's close rule is the program's:
// - proof progress: its payer may close it at any time;
// - root path, root, commitment: once their proof window is over (Clock >= proof deadline),
//   ADR 0002 for the staged root and path;
// - tip terms and claim: once collected and the proof window is over;
// - PDA pre-work receipt: only strictly after the proof deadline (Clock > proof deadline), ADR 0001.
// A collected journey and an expired one (no claim admitted before the proof deadline) climb
// the same ladder: an expired journey just holds no claim or tip terms.

export type NativeJourneyKindV1 = "direct" | "paid-tip" | "pda-paid-tip"
  | "aggregate" | "aggregate-paid-tip" | "aggregate-pda-paid-tip";
export type NativeCleanupAccountV1 = "root-path" | "proof" | "tip" | "claim" | "root" | "commitment" | "prework";
/** The journal action of each close (persisted in journals; never renamed). */
export const CLOSE_ACTIONS: Readonly<Record<NativeCleanupAccountV1, string>> = {
  "root-path": "close-root-path", proof: "close-progress", tip: "close-tip", claim: "close-claim",
  root: "close-root", commitment: "close-commitment", prework: "close-prework",
};
/** The IDL account type each ladder account decodes as. */
export const CLEANUP_ACCOUNT_TYPES: Readonly<Record<NativeCleanupAccountV1, string>> = { "root-path": "nativeRootPath",
  proof: "nativeVerification", tip: "nativeTip", claim: "nativeClaim", root: "nativeRoot",
  commitment: "nativeCommitment", prework: "nativePdaWorkConsent" };
const ORDER: ReadonlyArray<NativeCleanupAccountV1> = ["root-path", "proof", "tip", "claim", "root", "commitment", "prework"];

export function journeyKindV1(options: { aggregate: boolean; paidTip: boolean; pda: boolean }): NativeJourneyKindV1 {
  const tip = options.pda ? "pda-paid-tip" : options.paidTip ? "paid-tip" : undefined;
  return options.aggregate ? (tip ? `aggregate-${tip}` : "aggregate") : tip ?? "direct";
}
/** The accounts a journey of this kind can hold, in close order. */
export function cleanupAccountsV1(kind: NativeJourneyKindV1): ReadonlyArray<NativeCleanupAccountV1> {
  const aggregate = kind.startsWith("aggregate"), paid = kind.endsWith("paid-tip"), pda = kind.endsWith("pda-paid-tip");
  return ORDER.filter((account) => account === "root-path" || account === "root" ? aggregate
    : account === "commitment" ? !aggregate : account === "tip" ? paid : account === "prework" ? pda : true);
}

export interface NativeCleanupStepV1 {
  /** The close to send now, if any. */
  next?: NativeCleanupAccountV1;
  /** Every close allowed now, in order (the atomic cleanup sends them together). */
  closable: ReadonlyArray<NativeCleanupAccountV1>;
  /** Some account is still held but not yet closable: wait for the clock. */
  waiting: boolean;
}
/** The next close of a journey of `kind` that still holds `open`, at Clock `now`. A `collected`
 * journey's claim (and any tip terms) has been collected; an `expired` one admitted no claim. */
export function nextCloseV1(kind: NativeJourneyKindV1, open: ReadonlySet<NativeCleanupAccountV1>,
  now: bigint, proofDeadline: bigint, phase: "collected" | "expired"): NativeCleanupStepV1 {
  const collected = phase === "collected";
  const allowed = (account: NativeCleanupAccountV1) => account === "proof" ? true
    : account === "prework" ? now > proofDeadline
      : account === "tip" || account === "claim" ? collected && now >= proofDeadline
        : now >= proofDeadline;
  const held = cleanupAccountsV1(kind).filter((account) => open.has(account));
  const closable = held.filter(allowed);
  return { ...(closable[0] ? { next: closable[0] } : {}), closable, waiting: closable.length < held.length };
}

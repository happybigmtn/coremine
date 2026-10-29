import { keccak_256 } from "@noble/hashes/sha3.js";
import { commitmentRootFromPathV1, publishedCommitmentRootV1 } from "./root-v1.js";

export type NativeAggregatePlanV1 =
  | { readonly kind: "root"; readonly position: bigint; readonly siblings: ReadonlyArray<Uint8Array> }
  | { readonly kind: "leaves"; readonly position: bigint; readonly commitments: ReadonlyArray<Uint8Array | null> };
const hashLeaf = (value: Uint8Array) => keccak_256(Uint8Array.from([0, ...value]));
const hashInner = (left: Uint8Array, right: Uint8Array) => keccak_256(Uint8Array.from([1, ...left, ...right]));
function copyWord(value: Uint8Array): Uint8Array {
  if (value.length !== 32) throw new Error("Aggregate hashes must be32 bytes");
  return Uint8Array.from(value);
}
export function copyNativeAggregatePlanV1(plan: NativeAggregatePlanV1): NativeAggregatePlanV1 {
  if (typeof plan.position !== "bigint" || plan.position < 0n) throw new Error("Invalid aggregate position");
  if (plan.kind === "root") {
    if (plan.siblings.length > 24 || plan.position >= 1n << BigInt(plan.siblings.length)) throw new Error("Invalid aggregate depth/position");
    return Object.freeze({ ...plan, siblings: Object.freeze(plan.siblings.map(copyWord)) });
  }
  if (plan.kind !== "leaves" || plan.commitments.length < 1 || plan.commitments.length > 16
    || plan.position >= BigInt(plan.commitments.length) || plan.commitments[Number(plan.position)] !== null
    || plan.commitments.filter(value => value === null).length !== 1) throw new Error("Published aggregate requires exactly one positioned local commitment");
  return Object.freeze({ ...plan, commitments: Object.freeze(plan.commitments.map(value => value === null ? null : copyWord(value))) });
}
// Exactly one local work item is inserted into an ordered finite publication.
// Other commitments reveal neither their fingerprint nor their delayed result.
export function prepareNativeAggregateV1(plan: NativeAggregatePlanV1, commitment: Uint8Array): {
  value: Uint8Array; siblings: Array<Uint8Array>; commitments?: Array<Uint8Array>;
} {
  copyWord(commitment);
  if (plan.kind === "root") return { value: commitmentRootFromPathV1(commitment, plan.position, plan.siblings), siblings: plan.siblings.map(copyWord) };
  const commitments = plan.commitments.map(value => value === null ? copyWord(commitment) : copyWord(value));
  let row: Array<Uint8Array> = commitments.map(hashLeaf);
  let width = 1, position = Number(plan.position);
  while (width < row.length) width *= 2;
  while (row.length < width) row.push(new Uint8Array(32));
  const siblings: Array<Uint8Array> = [];
  while (row.length > 1) {
    siblings.push(copyWord(row[position ^ 1]));
    const next: Array<Uint8Array> = [];
    for (let index = 0; index < row.length; index += 2) next.push(hashInner(row[index], row[index + 1]));
    position = Math.floor(position / 2); row = next;
  }
  const value = publishedCommitmentRootV1(commitments);
  if (Buffer.compare(value, commitmentRootFromPathV1(commitment, plan.position, siblings)) !== 0) throw new Error("Published aggregate membership differs");
  return { value, siblings, commitments };
}
export function nativeAggregateBindingV1(plan: NativeAggregatePlanV1): unknown {
  const hex = (value: Uint8Array) => Buffer.from(value).toString("hex");
  return plan.kind === "root" ? { kind: plan.kind, position: plan.position.toString(), siblings: plan.siblings.map(hex) }
    : { kind: plan.kind, position: plan.position.toString(), commitments: plan.commitments.map(value => value === null ? null : hex(value)) };
}

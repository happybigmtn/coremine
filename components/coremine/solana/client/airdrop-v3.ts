import type { Program } from "@anchor-lang/core";
import { keccak_256 } from "@noble/hashes/sha3.js";
import { address, getAddressEncoder, getProgramDerivedAddress, type Address, type TransactionSigner } from "@solana/kit";
import type { Solana } from "../idl/coremine.js";
import { getCreateAssociatedTokenIdempotentInstruction, ASSOCIATED_TOKEN_PROGRAM_ADDRESS } from "@solana-program/token";
import type { CoremineTokenGate } from "../idl/token-gate.js";

export interface AirdropDomainV3 {
  genesis: Uint8Array;
  miningProgram: Address;
  tokenGateProgram: Address;
  currency: Address;
  mint: Address;
  decimals: number;
}
const encodeAddress = getAddressEncoder();
const text = (value: string) => new TextEncoder().encode(value);
const MAX_U64 = (1n << 64n) - 1n;
export function airdropMinorUnitsV3(value: bigint | string, decimals: number): bigint {
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 19)
    throw new Error("Unsupported deployment decimals");
  if (typeof value !== "bigint" && typeof value !== "string")
    throw new Error("Integer bigint or canonical string required");
  if (typeof value !== "bigint" && !/^(0|[1-9][0-9]*)$/.test(value))
    throw new Error("Canonical unsigned minor-unit integer required");
  const amount = typeof value === "bigint" ? value : BigInt(value);
  if (amount < 0n || amount > MAX_U64) throw new Error("Amount exceeds u64 deployment units");
  return amount;
}
export function airdropMajorToMinorV3(value: string, decimals: number): bigint {
  airdropMinorUnitsV3(0n, decimals);
  if (!/^(0|[1-9][0-9]*)(\.[0-9]+)?$/.test(value))
    throw new Error("Canonical decimal amount required");
  const [whole, fractional = ""] = value.split(".");
  if (fractional.length > decimals) throw new Error("Amount is not representable in deployment units");
  return airdropMinorUnitsV3(BigInt(whole) * 10n ** BigInt(decimals)
    + BigInt(fractional.padEnd(decimals, "0") || "0"), decimals);
}
function bytes32(value: Uint8Array): Uint8Array {
  if (value.length !== 32) throw new Error("Exactly32 bytes required");
  return value;
}
function concatenate(parts: ReadonlyArray<Uint8Array>): Uint8Array {
  const result = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let offset = 0;
  for (const part of parts) { result.set(part, offset); offset += part.length; }
  return result;
}
export function airdropLeafV3(domain: AirdropDomainV3, recipient: Address, amount: bigint): Uint8Array {
  const minor = airdropMinorUnitsV3(amount, domain.decimals);
  const encodedAmount = new Uint8Array(8);
  new DataView(encodedAmount.buffer).setBigUint64(0, minor, false);
  return keccak_256(concatenate([
    new Uint8Array([0]), text("Coremine-Solana-airdrop-v3"), bytes32(domain.genesis),
    new Uint8Array(encodeAddress.encode(domain.miningProgram)),
    new Uint8Array(encodeAddress.encode(domain.tokenGateProgram)),
    new Uint8Array(encodeAddress.encode(domain.currency)),
    new Uint8Array(encodeAddress.encode(domain.mint)),
    new Uint8Array(encodeAddress.encode(recipient)), encodedAmount, new Uint8Array([domain.decimals]),
  ]));
}
export function airdropRootV3(leaf: Uint8Array, position: bigint, path: ReadonlyArray<Uint8Array>): Uint8Array {
  if (path.length > 32 || position < 0n || position >> BigInt(path.length) !== 0n)
    throw new Error("Unreadable airdrop position/path");
  let node = bytes32(leaf);
  for (const [level, sibling] of path.entries()) {
    const parts = (position >> BigInt(level)) & 1n
      ? [bytes32(sibling), node] : [node, bytes32(sibling)];
    node = keccak_256(concatenate([new Uint8Array([1]), ...parts]));
  }
  return node;
}
export async function deriveNativeAirdropV3(currency: Address, tokenGateProgram: Address): Promise<Address> {
  return (await getProgramDerivedAddress({ programAddress: tokenGateProgram,
    seeds: [text("native-airdrop-v3"), encodeAddress.encode(currency)] }))[0];
}
export async function deriveNativeAirdropClaimV3(
  airdrop: Address, recipient: Address, tokenGateProgram: Address,
): Promise<Address> {
  return (await getProgramDerivedAddress({ programAddress: tokenGateProgram,
    seeds: [text("airdrop-claim-v3"), encodeAddress.encode(airdrop), encodeAddress.encode(recipient)] }))[0];
}

// Requires actual future v3 IDL generation; the sealed v2 type intentionally stays untouched.
export function buildNativeAirdropClaimV3(
  program: Program<Solana>,
  input: { recipient: Address; amount: bigint; position: bigint; path: ReadonlyArray<Uint8Array> },
  accounts: { payer: Address; currency: Address; supply: Address; airdrop: Address;
    claim: Address; mint: Address; recipient: Address; destination: Address;
    tokenGateProgram: Address; tokenProgram: Address; associatedTokenProgram: Address; systemProgram: Address },
  decimals: number,
) {
  airdropMinorUnitsV3(input.amount, decimals);
  airdropRootV3(new Uint8Array(32), input.position, input.path);
  if (input.recipient !== accounts.recipient) throw new Error("Recipient binding mismatch");
  const { recipient: _recipient, associatedTokenProgram: _associatedTokenProgram, ...claimAccounts } = accounts;
  return program.instruction.claimNativeAirdrop(input.recipient, input.amount, input.position,
    input.path.map((sibling) => Array.from(sibling)), { accounts: claimAccounts });
}

export interface PreparedAirdropProofV3 {
  domain: AirdropDomainV3; root: Uint8Array; airdrop: Address; authority: Address;
  recipient: Address; amount: bigint; position: bigint; path: ReadonlyArray<Uint8Array>;
  transcript: Uint8Array; proof: Address;
}
export interface AirdropProofCursorV3 {
  authority: Address; airdrop: Address; recipient: Address; currency: Address; mint: Address;
  genesis: Uint8Array; root: Uint8Array; node: Uint8Array; transcript: Uint8Array;
  amount: bigint; position: bigint; depth: number; processed: number; initialized: number;
}
const sameBytes = (left: Uint8Array, right: Uint8Array) =>
  left.length === right.length && left.every((byte, index) => byte === right[index]);
export function airdropProofTranscriptV3(
  domain: AirdropDomainV3, root: Uint8Array, airdrop: Address,
  recipient: Address, amount: bigint, position: bigint, depth: number,
): Uint8Array {
  if (!Number.isInteger(depth) || depth < 0 || depth > 32 || position < 0n
    || position >> BigInt(depth) !== 0n) throw new Error("Unreadable proof depth/position");
  const encodedPosition = new Uint8Array(8);
  new DataView(encodedPosition.buffer).setBigUint64(0, position, false);
  return keccak_256(concatenate([text("Coremine-Solana-airdrop-proof-v3"),
    new Uint8Array(encodeAddress.encode(airdrop)), bytes32(root),
    airdropLeafV3(domain, recipient, amount), encodedPosition, new Uint8Array([depth])]));
}
export async function prepareNativeAirdropProofV3(
  domain: AirdropDomainV3, root: Uint8Array, airdrop: Address, authority: Address,
  recipient: Address, amount: bigint, position: bigint, path: ReadonlyArray<Uint8Array>,
): Promise<PreparedAirdropProofV3> {
  if (airdrop !== await deriveNativeAirdropV3(domain.currency, domain.tokenGateProgram))
    throw new Error("Airdrop deployment PDA mismatch");
  const siblings = path.map((sibling) => new Uint8Array(bytes32(sibling)));
  const leaf = airdropLeafV3(domain, recipient, amount);
  if (!sameBytes(airdropRootV3(leaf, position, siblings), bytes32(root)))
    throw new Error("Entitlement does not reach the configured root");
  const transcript = airdropProofTranscriptV3(domain, root, airdrop, recipient, amount, position, siblings.length);
  const proof = (await getProgramDerivedAddress({ programAddress: domain.tokenGateProgram,
    seeds: [text("airdrop-proof-v3"), encodeAddress.encode(airdrop), encodeAddress.encode(authority), transcript] }))[0];
  return { domain: { ...domain, genesis: new Uint8Array(domain.genesis) }, root: new Uint8Array(root),
    airdrop, authority, recipient, amount, position, path: siblings, transcript, proof };
}
export function validateAirdropProofCursorV3(plan: PreparedAirdropProofV3, cursor: AirdropProofCursorV3): void {
  if (!sameBytes(airdropProofTranscriptV3(plan.domain, plan.root, plan.airdrop, plan.recipient,
    plan.amount, plan.position, plan.path.length), plan.transcript)
    || !sameBytes(airdropRootV3(airdropLeafV3(plan.domain, plan.recipient, plan.amount), plan.position, plan.path), plan.root))
    throw new Error("Prepared proof context/path was altered");
  if (cursor.initialized !== 1 || cursor.authority !== plan.authority || cursor.airdrop !== plan.airdrop
    || cursor.recipient !== plan.recipient || cursor.currency !== plan.domain.currency || cursor.mint !== plan.domain.mint
    || cursor.amount !== plan.amount || cursor.position !== plan.position || cursor.depth !== plan.path.length
    || !Number.isInteger(cursor.processed) || cursor.processed < 0 || cursor.processed > cursor.depth
    || !sameBytes(cursor.genesis, plan.domain.genesis) || !sameBytes(cursor.root, plan.root)
    || !sameBytes(cursor.transcript, plan.transcript)) throw new Error("Immutable proof checkpoint binding mismatch");
  const mask = (1n << BigInt(cursor.processed)) - 1n;
  const expected = airdropRootV3(airdropLeafV3(plan.domain, plan.recipient, plan.amount),
    plan.position & mask, plan.path.slice(0, cursor.processed));
  if (!sameBytes(cursor.node, expected)) throw new Error("Proof cursor does not match ordered siblings");
}

// Builders produce finite instructions only; callers retain finalized journaling/read fences.
// After interruption, fetch the actual Gate-owned proof account and validate its cursor
// before selecting the next offset. Never assume an unconfirmed append took effect.
export function buildBeginAirdropProofV3(gate: Program<CoremineTokenGate>, plan: PreparedAirdropProofV3) {
  return gate.instruction.beginAirdropProofV3(plan.recipient, plan.amount, plan.position,
    plan.path.length, Array.from(plan.transcript), { accounts: {
      authority: plan.authority, airdrop: plan.airdrop, proof: plan.proof,
      systemProgram: address("11111111111111111111111111111111"),
    } });
}
export function buildAppendAirdropProofV3(
  gate: Program<CoremineTokenGate>, plan: PreparedAirdropProofV3, cursor: AirdropProofCursorV3,
) {
  validateAirdropProofCursorV3(plan, cursor);
  if (cursor.processed === plan.path.length) throw new Error("Proof already complete");
  const chunk = plan.path.slice(cursor.processed, cursor.processed + 8);
  return gate.instruction.appendAirdropProofV3(cursor.processed,
    chunk.map((sibling) => Array.from(sibling)), { accounts: {
      authority: plan.authority, airdrop: plan.airdrop, proof: plan.proof,
    } });
}
export function buildFinalizeAirdropProofV3(
  mine: Program<Solana>, plan: PreparedAirdropProofV3, cursor: AirdropProofCursorV3,
  accounts: { payer: Address; currency: Address; supply: Address; airdrop: Address; proof: Address;
    claim: Address; mint: Address; recipient: Address; destination: Address; tokenGateProgram: Address;
    tokenProgram: Address; associatedTokenProgram: Address; systemProgram: Address },
) {
  validateAirdropProofCursorV3(plan, cursor);
  if (cursor.processed !== plan.path.length || !sameBytes(cursor.node, plan.root))
    throw new Error("Proof is not completely verified");
  if (accounts.currency !== plan.domain.currency || accounts.mint !== plan.domain.mint
    || accounts.airdrop !== plan.airdrop || accounts.proof !== plan.proof
    || accounts.recipient !== plan.recipient || accounts.tokenGateProgram !== plan.domain.tokenGateProgram)
    throw new Error("Finalization deployment/recipient binding mismatch");
  const { recipient: _recipient, associatedTokenProgram: _associatedTokenProgram, ...claimAccounts } = accounts;
  return mine.instruction.claimNativeAirdropStaged({ accounts: claimAccounts });
}
export function buildCloseAirdropProofV3(gate: Program<CoremineTokenGate>, plan: PreparedAirdropProofV3) {
  return gate.instruction.closeAirdropProofV3({ accounts: { authority: plan.authority, proof: plan.proof } });
}

export interface AirdropRecipientAtaV3 {
  payer: Address; destination: Address; recipient: Address; mint: Address;
  tokenProgram: Address; associatedTokenProgram: Address; systemProgram: Address;
}
// The recipient is readonly in the standard ATA instruction, and has no separate
// account role in issuance. This also supports off-curve PDAs and executables.
export function buildAirdropRecipientAtaV3(payer: TransactionSigner, accounts: AirdropRecipientAtaV3) {
  if (payer.address !== accounts.payer || accounts.associatedTokenProgram !== ASSOCIATED_TOKEN_PROGRAM_ADDRESS
    || accounts.systemProgram !== address("11111111111111111111111111111111"))
    throw new Error("ATA payer/program binding mismatch");
  return getCreateAssociatedTokenIdempotentInstruction({ payer, ata: accounts.destination,
    owner: accounts.recipient, mint: accounts.mint, tokenProgram: accounts.tokenProgram,
    systemProgram: accounts.systemProgram });
}
// Keep this ordered pair in ONE finalized-journal transaction. Splitting it would
// change the promised rollback/rent behavior on a refused claim. No signing occurs here.
export function buildNativeAirdropClaimInstructionsV3(
  program: Program<Solana>, payer: TransactionSigner,
  input: Parameters<typeof buildNativeAirdropClaimV3>[1],
  accounts: Parameters<typeof buildNativeAirdropClaimV3>[2], decimals: number,
) {
  return [buildAirdropRecipientAtaV3(payer, accounts),
    buildNativeAirdropClaimV3(program, input, accounts, decimals)] as const;
}
export function buildFinalizeAirdropProofInstructionsV3(
  mine: Program<Solana>, payer: TransactionSigner, plan: PreparedAirdropProofV3,
  cursor: AirdropProofCursorV3, accounts: Parameters<typeof buildFinalizeAirdropProofV3>[3],
) {
  return [buildAirdropRecipientAtaV3(payer, accounts),
    buildFinalizeAirdropProofV3(mine, plan, cursor, accounts)] as const;
}

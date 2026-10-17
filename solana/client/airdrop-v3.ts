import type { Program } from "@anchor-lang/core";
import { keccak_256 } from "@noble/hashes/sha3.js";
import { getAddressEncoder, getProgramDerivedAddress, type Address } from "@solana/kit";
import type { Solana } from "../idl/coremine.js";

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
  return program.instruction.claimNativeAirdrop(input.recipient, input.amount, input.position,
    input.path.map((sibling) => Array.from(sibling)), { accounts });
}

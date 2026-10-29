import type { Program } from "@anchor-lang/core";
import { keccak_256 } from "@noble/hashes/sha3.js";
import { address, getAddressEncoder, getProgramDerivedAddress, type Address, type Instruction, type TransactionSigner } from "@solana/kit";
import { getCreateAssociatedTokenIdempotentInstruction } from "@solana-program/token";
import type { Solana } from "../idl/coremine.js";

const encoder=getAddressEncoder();
const bytes=(value:Address)=>Uint8Array.from(encoder.encode(value));
const text=(value:string)=>new TextEncoder().encode(value);
const join=(parts:ReadonlyArray<Uint8Array>)=>Uint8Array.from(parts.flatMap(part=>Array.from(part)));
const MAX_U64=(1n<<64n)-1n;
function word(value:bigint):Uint8Array {
  if(value<0n || value>MAX_U64)throw new Error("Native minor units/epoch exceed u64");
  const out=new Uint8Array(32);new DataView(out.buffer).setBigUint64(24,value,false);return out;
}
export interface NativeTipDomainV1 {
  genesis:Uint8Array; miningProgram:Address; currency:Address; epoch:Address;
  number:bigint; recipient:Address;
}
export function nativeTipAuthorizationHashV1(domain:NativeTipDomainV1,tip:bigint,payee:Address|null):Uint8Array {
  if(domain.genesis.length!==32)throw new Error("Genesis must be32 bytes");
  return keccak_256(join([text("Coremine-Solana-tip-consent-v1"),domain.genesis,bytes(domain.miningProgram),
    bytes(domain.currency),bytes(domain.epoch),word(domain.number),bytes(domain.recipient),word(tip),
    new Uint8Array([payee===null?0:1]),payee===null?new Uint8Array(32):bytes(payee)]));
}
export function nativeTipCommitmentV1(fingerprint:Uint8Array,tip:bigint,payee:Address|null):Uint8Array {
  if(fingerprint.length!==32)throw new Error("Work fingerprint must be32 bytes");
  return keccak_256(join([text("Coremine-solana-tip-v1"),fingerprint,word(tip),
    new Uint8Array([payee===null?0:1]),payee===null?new Uint8Array(32):bytes(payee)]));
}
export async function deriveNativeTipV1(claim:Address,miningProgram:Address):Promise<Address> {
  return (await getProgramDerivedAddress({programAddress:miningProgram,seeds:[text("native-tip-v1"),bytes(claim)]}))[0];
}
// Exact canonical subset of solana-ed25519-program3.0.0's real builder. Runtime
// accepts this instruction only after the native precompile verifies its signature.
export function buildNativeTipConsentV1(recipient:Address,digest:Uint8Array,signature:Uint8Array):Instruction {
  if(digest.length!==32 || signature.length!==64)throw new Error("Invalid native consent lengths");
  const data=new Uint8Array(144);data[0]=1;
  const view=new DataView(data.buffer);
  for(const [index,value] of [48,65535,16,65535,112,32,65535].entries())view.setUint16(2+index*2,value,true);
  data.set(bytes(recipient),16);data.set(signature,48);data.set(digest,112);
  return {programAddress:address("Ed25519SigVerify111111111111111111111111111"),accounts:[],data};
}
export interface TipAdmissionAccountsV1 {
  payer:Address; currency:Address; epoch:Address; verification:Address; commitment:Address;
  claim:Address; tipTerms:Address; recipientAuthority:Address|null; systemProgram:Address; instructions:Address;
}
export function buildNativeTipAdmissionV1(program:Program<Solana>,domain:NativeTipDomainV1,
  tip:bigint,payee:Address|null,maximumTip:bigint,accounts:TipAdmissionAccountsV1) {
  word(tip);word(maximumTip);
  if(tip===0n || tip>maximumTip)throw new Error("Tip exceeds positive deployment maximum; use legacy admission for zero");
  if(program.address!==domain.miningProgram || accounts.currency!==domain.currency || accounts.epoch!==domain.epoch
    || (accounts.recipientAuthority!==null && accounts.recipientAuthority!==domain.recipient))
    throw new Error("Native tip recipient/deployment binding mismatch");
  return program.instruction.admitNativeTip(tip,payee,{accounts:{...accounts,
    recipientAuthority:accounts.recipientAuthority??program.address}});
}
export function buildNativeTipAdmissionInstructionsV1(program:Program<Solana>,domain:NativeTipDomainV1,
  tip:bigint,payee:Address|null,maximumTip:bigint,accounts:TipAdmissionAccountsV1,prefix:Instruction,
  detachedSignature?:Uint8Array):ReadonlyArray<Instruction> {
  const admission=buildNativeTipAdmissionV1(program,domain,tip,payee,maximumTip,accounts);
  if(detachedSignature)return [buildNativeTipConsentV1(domain.recipient,
    nativeTipAuthorizationHashV1(domain,tip,payee),detachedSignature),prefix,admission];
  if(accounts.payer!==domain.recipient && accounts.recipientAuthority!==domain.recipient)
    throw new Error("Positive tip requires actual recipient co-signing or detached consent");
  return [prefix,admission];
}
export interface TipCollectionAccountsV1 {
  payer:Address; currency:Address; epoch:Address; claim:Address; tipTerms:Address; supply:Address;
  tokenGateProgram:Address; mint:Address; destination:Address; payeeDestination:Address|null;
  tokenProgram:Address; instructions:Address;
}
export function buildNativeTipCollectionInstructionsV1(program:Program<Solana>,payer:TransactionSigner,
  recipient:Address,paidTo:Address,accounts:TipCollectionAccountsV1,prefix:Instruction):ReadonlyArray<Instruction> {
  if(payer.address!==accounts.payer || (paidTo===recipient)!==(accounts.payeeDestination===null))
    throw new Error("Native collection payer/route mismatch");
  const instructions:Array<Instruction>=[getCreateAssociatedTokenIdempotentInstruction({payer,
    ata:accounts.destination,owner:recipient,mint:accounts.mint,tokenProgram:accounts.tokenProgram})];
  if(paidTo!==recipient)instructions.push(getCreateAssociatedTokenIdempotentInstruction({payer,
    ata:accounts.payeeDestination!,owner:paidTo,mint:accounts.mint,tokenProgram:accounts.tokenProgram}));
  // The epoch step stays immediately adjacent to issuance, after ATA preparation.
  instructions.push(prefix,program.instruction.collectNativeTip({accounts:{...accounts,payeeDestination:accounts.payeeDestination??program.address}}));return instructions;
}

import type { Program } from "@anchor-lang/core";
import { getAddressEncoder, getProgramDerivedAddress, getU64Encoder, type Address, type Instruction } from "@solana/kit";
import { keccak_256 } from "@noble/hashes/sha3.js";
import type { Solana } from "../idl/coremine.js";
import { nativeTipAuthorizationHashV1, type NativeTipDomainV1 } from "./tip-v1.js";
export const MAX_COMMITMENT_PATH=24;
export const MAX_PUBLISHED_LEAVES=16;
const encoder=getAddressEncoder();
const addressBytes=(value:Address)=>Uint8Array.from(encoder.encode(value));
const concat=(...parts:readonly Uint8Array[])=>new Uint8Array(Buffer.concat(parts));
const bytes=(v:Uint8Array)=>{if(v.length!==32)throw new Error("Expected32-byte commitment/hash");return Uint8Array.from(v);};
const leaf=(v:Uint8Array)=>keccak_256(concat(Uint8Array.of(0),bytes(v)));
const inner=(a:Uint8Array,b:Uint8Array)=>keccak_256(concat(Uint8Array.of(1),a,b));
const word=(n:bigint)=>new Uint8Array(getU64Encoder().encode(n));
export function commitmentRootFromPathV1(commitment:Uint8Array,position:bigint,siblings:readonly Uint8Array[]):Uint8Array {
  if(siblings.length>24 || position<0n || position>=1n<<BigInt(siblings.length))throw new Error("Ordered path position/depth out of range");
  return siblings.reduce((node,sibling,index)=>(position>>BigInt(index))&1n?inner(bytes(sibling),node):inner(node,bytes(sibling)),leaf(commitment));
}
export function publishedCommitmentRootV1(commitments:readonly Uint8Array[]):Uint8Array {
  if(commitments.length===0 || commitments.length>16)throw new Error("Native published-leaf count outside compiled limit");
  let row:Uint8Array[]=commitments.map(leaf);let width=1;while(width<row.length)width*=2;
  while(row.length<width)row.push(new Uint8Array(32));
  while(row.length>1){const next:Uint8Array[]=[];for(let i=0;i<row.length;i+=2)next.push(inner(row[i],row[i+1]));row=next;}
  return row[0];
}
export async function deriveNativeRootV1(program:Address,epoch:Address,value:Uint8Array):Promise<Address> {
  return (await getProgramDerivedAddress({programAddress:program,seeds:[new TextEncoder().encode("native-root"),addressBytes(epoch),bytes(value)]}))[0];
}
export function nativeRootPathBindingV1(domain:NativeTipDomainV1,verification:Address,transcript:Uint8Array,root:Address,rootValue:Uint8Array,
  authority:Address,position:bigint,siblings:readonly Uint8Array[],tip:bigint,payee:Address|null):{binding:Uint8Array;pathHash:Uint8Array} {
  if(siblings.length>24 || position<0n || position>=1n<<BigInt(siblings.length))throw new Error("Ordered path position/depth out of range");
  const pathHash=keccak_256(concat(...siblings.map(bytes)));
  const binding=keccak_256(concat(new TextEncoder().encode("Coremine-native-root-path-v1"),nativeTipAuthorizationHashV1(domain,tip,payee),
    addressBytes(verification),bytes(transcript),addressBytes(root),bytes(rootValue),addressBytes(authority),word(position),word(BigInt(siblings.length)),pathHash));
  return {binding,pathHash};
}
export async function deriveNativeRootPathV1(program:Address,verification:Address,authority:Address,binding:Uint8Array):Promise<Address> {
  return (await getProgramDerivedAddress({programAddress:program,seeds:[new TextEncoder().encode("native-root-path-v1"),addressBytes(verification),addressBytes(authority),bytes(binding)]}))[0];
}
/** Finite staged transport; callers retain actual finalized journal/fence policy.
 * No path is shortened and no client predicate replaces program validation. */
export function buildNativeRootPathWritesV1(program:Program<Solana>,accounts:{authority:Address;currency:Address;membership:Address;instructions:Address},siblings:readonly Uint8Array[],cursor=0):readonly Instruction[] {
  if(!Number.isSafeInteger(cursor) || cursor<0 || cursor>siblings.length || siblings.length>24)throw new Error("Invalid ordered membership cursor");
  const result:Instruction[]=[];
  for(let offset=cursor;offset<siblings.length;offset+=8)result.push(program.instruction.writeNativeRootPath(BigInt(offset),siblings.slice(offset,offset+8).map(s=>Array.from(bytes(s))),{accounts}));
  return result;
}

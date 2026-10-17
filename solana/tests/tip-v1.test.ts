import test from "node:test";
import assert from "node:assert/strict";
import { Program } from "@anchor-lang/core";
import { address,generateKeyPairSigner,signBytes,createSolanaRpcFromTransport,getProgramDerivedAddress,getAddressEncoder,
  createTransactionMessage,setTransactionMessageFeePayerSigner,setTransactionMessageLifetimeUsingBlockhash,
  appendTransactionMessageInstructions,addSignersToTransactionMessage,signTransactionMessageWithSigners,
  getBase64EncodedWireTransaction,blockhash,AccountRole,type Instruction } from "@solana/kit";
import idl from "../idl/coremine.json" with {type:"json"};
import type {Solana} from "../idl/coremine.js";
import {nativeTipAuthorizationHashV1,nativeTipCommitmentV1,deriveNativeTipV1,
  buildNativeTipAdmissionV1,buildNativeTipAdmissionInstructionsV1,buildNativeTipCollectionInstructionsV1,
  type NativeTipDomainV1,type TipAdmissionAccountsV1,type TipCollectionAccountsV1} from "../client/tip-v1.js";
const program=new Program<Solana>(idl,{rpc:createSolanaRpcFromTransport(async()=>{throw new Error("Unexpected transport use in serialization test");})});
const system=address("11111111111111111111111111111111");
const slotHashes=address("SysvarS1otHashes111111111111111111111111111");
const currency=address("SysvarC1ock11111111111111111111111111111111");
const instructions=address("Sysvar1nstructions1111111111111111111111111");
const mint=address("ComputeBudget111111111111111111111111111111");
const gate=address("3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs");
const token=address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
test("tip domains and explicit native-zero payee cannot alias open routing",()=>{
  const domain:NativeTipDomainV1={genesis:new Uint8Array(32).fill(7),miningProgram:program.address,
    currency,epoch:slotHashes,number:1n,recipient:mint};
  const original=nativeTipAuthorizationHashV1(domain,2n,null);
  for(const changed of [{...domain,genesis:new Uint8Array(32)}, {...domain,miningProgram:currency},
    {...domain,currency:mint},{...domain,epoch:mint},{...domain,number:2n},{...domain,recipient:currency}])
    assert.notDeepEqual(nativeTipAuthorizationHashV1(changed,2n,null),original);
  assert.notDeepEqual(nativeTipAuthorizationHashV1(domain,3n,null),original);
  assert.notDeepEqual(nativeTipAuthorizationHashV1(domain,2n,system),original);
  assert.notDeepEqual(nativeTipCommitmentV1(new Uint8Array(32),2n,null),nativeTipCommitmentV1(new Uint8Array(32),2n,system));
  assert.throws(()=>nativeTipCommitmentV1(new Uint8Array(32),1n<<64n,null));
});
test("actual generated admission and detached consent serialize signed bounded packets",async()=>{
  const payer=await generateKeyPairSigner(),recipient=await generateKeyPairSigner();
  const domain:NativeTipDomainV1={genesis:new Uint8Array(32).fill(7),miningProgram:program.address,
    currency,epoch:slotHashes,number:1n,recipient:recipient.address};
  const tipTerms=await deriveNativeTipV1(mint,program.address);
  const accounts:TipAdmissionAccountsV1={payer:payer.address,currency,epoch:slotHashes,
    verification:gate,commitment:system,claim:mint,tipTerms,recipientAuthority:null,systemProgram:system,instructions};
  const prefix=program.instruction.checkEpochAdvance({accounts:{currency,latestEpoch:program.address,slotHashes}});
  const digest=nativeTipAuthorizationHashV1(domain,2n,null);
  const signature=Uint8Array.from(await signBytes(recipient.keyPair.privateKey,digest));
  for(const detached of [true,false]) {
    const inputs=detached?accounts:{...accounts,recipientAuthority:recipient.address};
    const bundle=buildNativeTipAdmissionInstructionsV1(program,domain,2n,null,5n,inputs,prefix,detached?signature:undefined);
    assert.equal(bundle.at(-2),prefix);assert.equal(bundle.at(-1)?.programAddress,program.address);
    if(detached){assert.deepEqual(bundle[0].data?.slice(112),digest);assert.equal(bundle[0].data?.[0],1);}
    let message=appendTransactionMessageInstructions(bundle,setTransactionMessageLifetimeUsingBlockhash(
      {blockhash:blockhash("11111111111111111111111111111111"),lastValidBlockHeight:999n},
      setTransactionMessageFeePayerSigner(payer,createTransactionMessage({version:0}))));
    const signed=await signTransactionMessageWithSigners(addSignersToTransactionMessage(detached?[]:[recipient],message));
    assert.ok(Buffer.from(getBase64EncodedWireTransaction(signed),"base64").length<=1232);
  }
  assert.throws(()=>buildNativeTipAdmissionInstructionsV1(program,domain,2n,null,5n,accounts,prefix));
  assert.throws(()=>buildNativeTipAdmissionV1(program,domain,6n,null,5n,accounts));
  assert.throws(()=>buildNativeTipAdmissionV1(program,{...domain,currency:mint},2n,null,5n,accounts));
});
test("collection builders keep atomic ATA preparation before adjacent epoch prefix",async()=>{
  const payer=await generateKeyPairSigner();const owner=payer.address;const encode=getAddressEncoder();
  const associated=address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
  const ata=async(recipient:typeof owner)=>(await getProgramDerivedAddress({programAddress:associated,
    seeds:[encode.encode(recipient),encode.encode(token),encode.encode(mint)]}))[0];
  const prefix:Instruction=program.instruction.checkEpochAdvance({accounts:{currency,latestEpoch:program.address,slotHashes}});
  for(const paidTo of [owner,system]){
    const accounts:TipCollectionAccountsV1={payer:owner,currency,epoch:slotHashes,claim:mint,
      tipTerms:await deriveNativeTipV1(mint,program.address),supply:slotHashes,tokenGateProgram:gate,mint,
      destination:await ata(owner),payeeDestination:paidTo===owner?null:await ata(paidTo),tokenProgram:token,instructions};
    const bundle=buildNativeTipCollectionInstructionsV1(program,payer,owner,paidTo,accounts,prefix);
    assert.equal(bundle.length,paidTo===owner?3:4);assert.equal(bundle.at(-2),prefix);
    assert.equal(bundle[0].accounts?.[2].address,owner);assert.equal(bundle[0].accounts?.[2].role,AccountRole.READONLY);
    if(paidTo!==owner)assert.equal(bundle[1].accounts?.[2].address,system);
  }
});

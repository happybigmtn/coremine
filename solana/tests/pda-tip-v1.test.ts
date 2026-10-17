import test from "node:test";
import assert from "node:assert/strict";
import {Program} from "@anchor-lang/core";
import {address,AccountRole,createSolanaRpcFromTransport,generateKeyPairSigner,getProgramDerivedAddress,
  createTransactionMessage,appendTransactionMessageInstructions,setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,signTransactionMessageWithSigners,getBase64EncodedWireTransaction,blockhash,type Address} from "@solana/kit";
import idl from "../idl/coremine.json" with {type:"json"};
import type {Solana} from "../idl/coremine.js";
import {buildNativePdaTipConsentCpiV1,buildNativePdaTipHandoffV1,deriveNativePdaTipConsentV1} from "../client/pda-tip-v1.js";
const program=new Program<Solana>(idl,{rpc:createSolanaRpcFromTransport(async()=>{throw new Error("No offline transport");})});
const system=address("11111111111111111111111111111111");
const hashes=address("SysvarS1otHashes111111111111111111111111111");
const controller=address("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");
test("PDA handoff actual generated wire forms bounded sponsor-only signed packets",async()=>{
  const payer=await generateKeyPairSigner();
  const derive=async(programAddress:Address,seed:string)=>(await getProgramDerivedAddress({programAddress,
    seeds:[new TextEncoder().encode(seed)]}))[0];
  const recipient=await derive(controller,"tip-recipient");
  const currency=await derive(program.address,"currency"),epoch=await derive(program.address,"epoch"),claim=await derive(program.address,"claim");
  const accounts={payer:payer.address,currency,epoch,verification:await derive(program.address,"proof"),
    commitment:await derive(program.address,"commit"),claim,tipTerms:await derive(program.address,"terms"),
    consent:await deriveNativePdaTipConsentV1(claim,program.address)};
  const domain={genesis:new Uint8Array(32).fill(7),miningProgram:program.address,currency,epoch,number:1n,recipient};
  const advance=program.instruction.checkEpochAdvance({accounts:{currency,latestEpoch:epoch,slotHashes:hashes}});
  for(const payee of [null,system,recipient,payer.address]){
    const cpi=buildNativePdaTipConsentCpiV1(program,recipient,2n,payee,accounts);
    const proxy={...cpi,programAddress:controller,data:Uint8Array.from([...cpi.data!,1,0]),accounts:[
      ...cpi.accounts!.map(account=>account.address===recipient?{...account,role:AccountRole.READONLY}:account),
      {address:program.address,role:AccountRole.READONLY}]};
    const bundle=buildNativePdaTipHandoffV1(program,domain,2n,payee,5n,accounts,proxy,advance,epoch);
    assert.equal(bundle.length,4);assert.equal(bundle[0],advance);assert.equal(bundle[1],proxy);
    assert.equal(bundle[3].accounts?.[7].address,accounts.consent);
    const message=appendTransactionMessageInstructions(bundle,setTransactionMessageLifetimeUsingBlockhash({
      blockhash:blockhash("11111111111111111111111111111111"),lastValidBlockHeight:999n},
      setTransactionMessageFeePayerSigner(payer,createTransactionMessage({version:0}))));
    const signed=await signTransactionMessageWithSigners(message);
    const bytes=Buffer.from(getBase64EncodedWireTransaction(signed),"base64").length;
    assert.ok(bytes<=1232);assert.equal(Object.keys(signed.signatures).length,1);
    console.log(JSON.stringify({pda_client_signed_packet:{bytes,openRoute:payee===null,signatures:1}}));
    for(const changed of [{...domain,recipient:payer.address},{...domain,currency:epoch}])
      assert.throws(()=>buildNativePdaTipHandoffV1(program,changed,2n,payee,5n,accounts,proxy,advance,epoch));
    assert.throws(()=>buildNativePdaTipHandoffV1(program,domain,6n,payee,5n,accounts,proxy,advance,epoch));
    assert.throws(()=>buildNativePdaTipHandoffV1(program,domain,2n,payee,5n,accounts,{...proxy,programAddress:program.address},advance,epoch));
    assert.throws(()=>buildNativePdaTipHandoffV1(program,domain,2n,payee,5n,accounts,proxy,{...advance,data:new Uint8Array()},epoch));
  }
});

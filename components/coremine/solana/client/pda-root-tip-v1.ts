import type { Program } from "@anchor-lang/core";
import { address, getAddressEncoder, getProgramDerivedAddress, isOffCurveAddress, type Address, type Instruction } from "@solana/kit";
import type { Solana } from "../idl/coremine.js";
import { nativeTipAuthorizationHashV1, type NativeTipDomainV1 } from "./tip-v1.js";
const SYSTEM=address("11111111111111111111111111111111");
const INSTRUCTIONS=address("Sysvar1nstructions1111111111111111111111111");
const SLOT_HASHES=address("SysvarS1otHashes111111111111111111111111111");
export interface NativePdaRootTipAccountsV1 {
  payer:Address; currency:Address; epoch:Address; verification:Address; membership:Address;
  claim:Address; tipTerms:Address; consent:Address;
}
/** Actual Mine CPI wire for a recipient program's own invoke_signed adapter.
 * It cannot be sent as a top-level substitute for authenticated PDA consent. */
export function buildNativePdaRootTipConsentCpiV1(program:Program<Solana>,recipient:Address,
  tip:bigint,payee:Address|null,accounts:NativePdaRootTipAccountsV1):Instruction {
  return program.instruction.authorizeNativePdaRootTip(tip,payee,{accounts:{...accounts,
    recipient,systemProgram:SYSTEM,instructions:INSTRUCTIONS}});
}
/** Finite atomic handoff. The real recipient controller owns its instruction
 * data and invoke_signed implementation; this helper grants no PDA authority. */
export function buildNativePdaRootTipHandoffV1(program:Program<Solana>,domain:NativeTipDomainV1,
  tip:bigint,payee:Address|null,maximumTip:bigint,accounts:NativePdaRootTipAccountsV1,
  controller:Instruction,advance:Instruction,latestAfterAdvance:Address):readonly Instruction[] {
  nativeTipAuthorizationHashV1(domain,tip,payee);
  if(maximumTip<1n || maximumTip>(1n<<64n)-1n || tip<1n || tip>maximumTip)
    throw new Error("Tip exceeds positive deployment maximum");
  if(program.address!==domain.miningProgram || accounts.currency!==domain.currency
    || accounts.epoch!==domain.epoch || !isOffCurveAddress(domain.recipient))
    throw new Error("PDA recipient/deployment binding mismatch");
  if(controller.programAddress===program.address
    || !controller.accounts?.some(account=>account.address===domain.recipient))
    throw new Error("Actual recipient controller instruction required");
  const equals=(name:string)=>{
    const expected=program.idl.instructions.find(instruction=>instruction.name===name)?.discriminator;
    return expected!==undefined && advance.data?.length===expected.length
      && expected.every((value,index)=>advance.data?.[index]===value);
  };
  const index=equals("advanceEpoch")?1:equals("checkEpochAdvance")?0:-1;
  if(advance.programAddress!==program.address || index<0 || advance.accounts?.[index]?.address!==domain.currency)
    throw new Error("Authentic same-currency advancement prefix required");
  const check=program.instruction.checkEpochAdvance({accounts:{currency:accounts.currency,
    latestEpoch:latestAfterAdvance,slotHashes:SLOT_HASHES}});
  const admission=program.instruction.admitNativePdaRootTip(tip,payee,{accounts:{...accounts,
    systemProgram:SYSTEM,instructions:INSTRUCTIONS}});
  return [advance,controller,check,admission];
}

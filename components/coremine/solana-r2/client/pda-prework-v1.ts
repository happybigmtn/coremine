import type { NativePdaRootTipAccountsV1 } from "./pda-root-tip-v1.js";
import type { Program } from "@anchor-lang/core";
import { getAddressEncoder, getProgramDerivedAddress, type Address, type Instruction } from "@solana/kit";
import type { Solana } from "../idl/coremine.js";
import type { NativePdaTipAccountsV1 } from "./pda-tip-v1.js";

/** The recipient program owns its real invoke_signed adapter. No admin/sponsor
 * signature can implement this interface's runtime PDA authority. */
export interface NativePdaWorkerAuthorizationV1 {
  readonly controller: Address;
  readonly rootAdmissionInstruction?: (accounts: NativePdaRootTipAccountsV1, tip: bigint, payee: Address|null) => Instruction;
  readonly admissionInstruction: (accounts: NativePdaTipAccountsV1, tip: bigint, payee: Address|null) => Instruction;
}
export async function deriveNativePdaWorkConsentV1(program:Address,currency:Address,epoch:Address,recipient:Address):Promise<Address> {
  return (await getProgramDerivedAddress({programAddress:program,seeds:[
    new TextEncoder().encode("native-pda-work-consent-v1"),
    ...[currency,epoch,recipient].map(value=>getAddressEncoder().encode(value)),
  ]}))[0];
}
export function buildNativePdaWorkConsentCpiV1(program:Program<Solana>,tip:bigint,payee:Address|null,
  accounts:{payer:Address;currency:Address;epoch:Address;recipient:Address;receipt:Address;systemProgram:Address;instructions:Address}):Instruction {
  return program.instruction.authorizeNativePdaWork(tip,payee,{accounts});
}

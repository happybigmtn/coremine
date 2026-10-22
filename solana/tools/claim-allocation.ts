// Claims a currency's single-leaf allocation (the r3 team allocation) for its recipient: the
// recipient's associated token account is created if needed and claim_native_airdrop mints the
// whole leaf amount to it, in one transaction the payer signs. The recipient's key is never
// needed. Rerunnable: a claimed allocation reports `already_claimed` and sends nothing. It prints
// no key material.
//   node --import tsx tools/claim-allocation.ts --artifact <prepared> --keypair <payer> --url <RPC> --recipient <address>
import { parseArgs } from "node:util";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  address,
  appendTransactionMessageInstructions,
  createTransactionMessage,
  getBase64EncodedWireTransaction,
  getSignatureFromTransaction,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type TransactionSigner,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import { ASSOCIATED_TOKEN_PROGRAM_ADDRESS, findAssociatedTokenPda, getTokenDecoder } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { buildNativeAirdropClaimInstructionsV3, deriveNativeAirdropClaimV3 } from "../client/airdrop-v3.js";
import { PROGRAM, TOKEN_GATE } from "../client/admitted-deployment.js";
import { createWorkerRpc } from "../client/rpc.js";
import { loadSigner } from "../client/worker.js";
import { readPrepared } from "./create-currency.js";

const SYSTEM = address("11111111111111111111111111111111");
const USAGE = "usage: claim-allocation.ts --artifact <prepared deployment JSON> --keypair <payer> --url <RPC URL> --recipient <address>";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}
type Prepared = Awaited<ReturnType<typeof readPrepared>> & { supply: Address; airdrop: Address; tokenProgram: Address;
  program: string; tokenGateProgram: string; units: { decimals: number; airdropCeiling: string } };

/** The ATA creation and the claim of a single-leaf allocation of `amount` to `recipient`. */
export async function allocationClaimInstructionsV1(prepared: Prepared, payer: TransactionSigner, recipient: Address,
  amount: bigint): Promise<{ instructions: ReadonlyArray<Instruction>; receipt: Address; destination: Address }> {
  const program = new Program<Solana>(idl as Solana, { rpc: undefined as never });
  const [destination] = await findAssociatedTokenPda({ owner: recipient, mint: prepared.mint, tokenProgram: prepared.tokenProgram });
  const receipt = await deriveNativeAirdropClaimV3(prepared.airdrop, recipient, TOKEN_GATE);
  const instructions = buildNativeAirdropClaimInstructionsV3(program, payer,
    { recipient, amount, position: 0n, path: [] },
    { payer: payer.address, currency: prepared.currency, supply: prepared.supply, airdrop: prepared.airdrop, claim: receipt,
      mint: prepared.mint, recipient, destination, tokenGateProgram: TOKEN_GATE, tokenProgram: prepared.tokenProgram,
      associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ADDRESS, systemProgram: SYSTEM }, prepared.units.decimals);
  return { instructions, receipt, destination };
}

async function claim(argv: ReadonlyArray<string>) {
  let values;
  try {
    values = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
      artifact: { type: "string" }, keypair: { type: "string" }, url: { type: "string" }, recipient: { type: "string" } } }).values;
  } catch { throw new Refused("invalid_arguments", USAGE); }
  if (!values.artifact || !values.keypair || !values.url || !values.recipient) throw new Refused("invalid_arguments", USAGE);
  let recipient: Address;
  try { recipient = address(values.recipient); } catch { throw new Refused("invalid_arguments", "--recipient must be a Solana address"); }
  const prepared = await readPrepared(values.artifact) as Prepared;
  if (prepared.program !== PROGRAM || prepared.tokenGateProgram !== TOKEN_GATE)
    throw new Refused("program_ids_differ", "the artifact was prepared for other program IDs than this source tree's");
  const amount = BigInt(prepared.units.airdropCeiling);
  if (amount === 0n) throw new Refused("no_allocation", "the currency has no allocation");
  let payer;
  try { payer = await loadSigner(values.keypair); }
  catch (thrown) { throw new Refused((thrown as { reason?: string }).reason ?? "invalid_keypair", String(thrown)); }
  const rpc = createWorkerRpc(values.url);
  if (await rpc.getGenesisHash().send() !== prepared.admission.genesis)
    throw new Refused("genesis_mismatch", "the RPC chain is not the artifact's chain");
  const { instructions, receipt, destination } = await allocationClaimInstructionsV1(prepared, payer, recipient, amount);
  const balance = async () => {
    const { value } = await rpc.getAccountInfo(destination, { encoding: "base64", commitment: "finalized" }).send();
    return value ? getTokenDecoder().decode(Buffer.from(value.data[0], "base64")).amount : 0n;
  };
  const report = { currency: prepared.currency, mint: prepared.mint, recipient, destination, receipt, amount: amount.toString() };
  if ((await rpc.getAccountInfo(receipt, { encoding: "base64", commitment: "finalized" }).send()).value)
    return { status: "already_claimed", ...report, balance: (await balance()).toString() };
  const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
  const transaction = await signTransactionMessageWithSigners(appendTransactionMessageInstructions(instructions,
    setTransactionMessageLifetimeUsingBlockhash(lifetime, setTransactionMessageFeePayerSigner(payer,
      createTransactionMessage({ version: 0 })))));
  const signature = getSignatureFromTransaction(transaction);
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction), { encoding: "base64" }).send();
  for (const deadline = Date.now() + 120_000; Date.now() < deadline;) {
    const [status] = (await rpc.getSignatureStatuses([signature]).send()).value;
    if (status?.err) throw new Error(`claim ${signature} failed: ${JSON.stringify(status.err, (_, v: unknown) =>
      typeof v === "bigint" ? v.toString() : v)}`);
    if (status?.confirmationStatus === "finalized") {
      const held = await balance();
      if (held < amount) throw new Error(`claim ${signature} finalized but ${destination} holds ${held}`);
      return { status: "claimed", ...report, signature, slot: status.slot.toString(), balance: held.toString() };
    }
    await new Promise((done) => setTimeout(done, 500));
  }
  throw new Error(`claim ${signature} was not finalized; rerun to reconcile`);
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let result: { exitCode: number; output: Record<string, unknown> };
  try { result = { exitCode: 0, output: await claim(process.argv.slice(2)) }; }
  catch (thrown) {
    result = thrown instanceof Refused
      ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
      : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
  }
  process.stdout.write(`${JSON.stringify({ version: 1, ...result.output })}\n`);
  process.exitCode = result.exitCode;
}

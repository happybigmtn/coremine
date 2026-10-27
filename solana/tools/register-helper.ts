// The recipient authorizes a helper (fee-paying) key for a currency: one `register_helper`
// transaction that the recipient's own key signs and pays for. A worker whose payer is not its
// recipient needs this record to begin and admit proofs (see docs/native-claim-gas.md).
// Registering again replaces the terms and resets the count. It prints no key material.
//   node --import tsx tools/register-helper.ts --keypair <recipient> --helper <payer address> \
//     --currency <address> --url <RPC> [--days 29] [--max-claims 100000] [--dry-run]
import { parseArgs } from "node:util";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  address,
  appendTransactionMessageInstructions,
  createTransactionMessage,
  getAddressEncoder,
  getBase64EncodedWireTransaction,
  getProgramDerivedAddress,
  getSignatureFromTransaction,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { PROGRAM } from "../client/admitted-deployment.js";
import { createWorkerRpc } from "../client/rpc.js";
import { loadSigner } from "../client/worker.js";

const SYSTEM = address("11111111111111111111111111111111");
const USAGE = "usage: register-helper.ts --keypair <recipient> --helper <address> --currency <address> --url <RPC URL> "
  + "[--days 1..29] [--max-claims <n>] [--dry-run]";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}

async function register(argv: ReadonlyArray<string>) {
  let values;
  try {
    values = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
      keypair: { type: "string" }, helper: { type: "string" }, currency: { type: "string" }, url: { type: "string" },
      days: { type: "string", default: "29" }, "max-claims": { type: "string", default: "100000" },
      "dry-run": { type: "boolean", default: false } } }).values;
  } catch { throw new Refused("invalid_arguments", USAGE); }
  if (!values.keypair || !values.helper || !values.currency || !values.url) throw new Refused("invalid_arguments", USAGE);
  const days = Number(values.days);
  const maxClaims = BigInt(values["max-claims"]!);
  if (!Number.isInteger(days) || days < 1 || days > 29 || maxClaims < 1n) throw new Refused("invalid_arguments", USAGE);
  let helper: Address, currency: Address;
  try { helper = address(values.helper); currency = address(values.currency); }
  catch { throw new Refused("invalid_arguments", "--helper and --currency must be Solana addresses"); }
  let recipient;
  try { recipient = await loadSigner(values.keypair); }
  catch (thrown) { throw new Refused((thrown as { reason?: string }).reason ?? "invalid_keypair", String(thrown)); }
  if (recipient.address === helper) throw new Refused("same_key", "the helper must not be the recipient");
  const rpc = createWorkerRpc(values.url);
  const enc = getAddressEncoder();
  const [record] = await getProgramDerivedAddress({ programAddress: PROGRAM, seeds: [
    new TextEncoder().encode("native-helper"), enc.encode(currency), enc.encode(recipient.address), enc.encode(helper)] });
  const slot = await rpc.getSlot({ commitment: "finalized" }).send();
  const now = Number(await rpc.getBlockTime(slot).send());
  const expires = BigInt(now + days * 86_400);
  const program = new Program<Solana>(idl as Solana, { rpc: undefined as never });
  const instruction = program.instruction.registerHelper(helper, expires, maxClaims,
    { accounts: { recipient: recipient.address, currency, record, systemProgram: SYSTEM } });
  const report = { recipient: recipient.address, helper, currency, record, expires: expires.toString(),
    maxClaims: maxClaims.toString() };
  if (values["dry-run"]) return { status: "dry_run", ...report };
  const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
  const transaction = await signTransactionMessageWithSigners(appendTransactionMessageInstructions([instruction],
    setTransactionMessageLifetimeUsingBlockhash(lifetime, setTransactionMessageFeePayerSigner(recipient,
      createTransactionMessage({ version: 0 })))));
  const signature = getSignatureFromTransaction(transaction);
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction), { encoding: "base64" }).send();
  for (const deadline = Date.now() + 120_000; Date.now() < deadline;) {
    const [status] = (await rpc.getSignatureStatuses([signature]).send()).value;
    if (status?.err) throw new Error(`register_helper ${signature} failed: ${JSON.stringify(status.err, (_, v: unknown) =>
      typeof v === "bigint" ? v.toString() : v)}`);
    if (status?.confirmationStatus === "finalized") return { status: "registered", ...report, signature, slot: status.slot.toString() };
    await new Promise((done) => setTimeout(done, 500));
  }
  throw new Error(`register_helper ${signature} was not finalized; rerun to reconcile`);
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let result: { exitCode: number; output: Record<string, unknown> };
  try { result = { exitCode: 0, output: await register(process.argv.slice(2)) }; }
  catch (thrown) {
    result = thrown instanceof Refused
      ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
      : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
  }
  process.stdout.write(`${JSON.stringify({ version: 1, ...result.output })}\n`);
  process.exitCode = result.exitCode;
}

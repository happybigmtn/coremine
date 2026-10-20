// The founder signs and sends the create_currency_v3 instruction that
// `npm run prepare:deployment` printed, on the chain the artifact names, and waits until it
// is finalized. It refuses before signing when the artifact was changed, the keypair is not
// private or not the artifact's founder, the RPC serves another chain, or the currency
// exists. It prints one JSON document.
import { parseArgs } from "node:util";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { type Address } from "@solana/kit";
import { createWorkerRpc } from "../client/rpc.js";
import { loadSigner } from "../client/worker.js";
import { sendPreparedCurrency } from "../client/network-deployment.js";

const USAGE = "usage: create-currency.ts --artifact <prepared deployment JSON> --keypair <founder keypair> --url <RPC URL>";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}
interface Prepared {
  format: string; founder: Address; currency: Address; mint: Address; sha256: string;
  admission: { genesis: string };
  instruction: { programAddress: Address; accounts: Array<{ address: Address; role: number }>; dataBase64: string };
}

/** The prepared artifact, unchanged since `prepare:deployment` hashed it. */
export async function readPrepared(path: string): Promise<Prepared> {
  let value: Prepared & Record<string, unknown>;
  try { value = JSON.parse(await readFile(path, "utf8")); }
  catch { throw new Refused("invalid_artifact", "the artifact is missing or is not JSON"); }
  const { sha256, ...artifact } = value;
  if (value.format !== "coremine-solana-unsigned-deployment-v1"
    || createHash("sha256").update(JSON.stringify(artifact)).digest("hex") !== sha256)
    throw new Refused("invalid_artifact", "the artifact is not an unchanged prepare:deployment output");
  return value;
}

async function createCurrency(argv: ReadonlyArray<string>) {
  let values;
  try {
    values = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
      artifact: { type: "string" }, keypair: { type: "string" }, url: { type: "string" } } }).values;
  } catch { throw new Refused("invalid_arguments", USAGE); }
  if (!values.artifact || !values.keypair || !values.url) throw new Refused("invalid_arguments", USAGE);
  const prepared = await readPrepared(values.artifact);
  let founder;
  try { founder = await loadSigner(values.keypair); }
  catch (thrown) { throw new Refused((thrown as { reason?: string }).reason ?? "invalid_keypair", String(thrown)); }
  if (founder.address !== prepared.founder)
    throw new Refused("founder_mismatch", `the keypair is ${founder.address}, the artifact's founder is ${prepared.founder}`);
  const rpc = createWorkerRpc(values.url);
  let genesis, existing;
  try {
    genesis = await rpc.getGenesisHash().send();
    existing = (await rpc.getAccountInfo(prepared.currency, { commitment: "finalized", encoding: "base64" }).send()).value;
  } catch { throw new Refused("rpc_unavailable", "the RPC endpoint did not answer"); }
  if (genesis !== prepared.admission.genesis)
    throw new Refused("genesis_mismatch", `the RPC serves ${genesis}, the artifact is for ${prepared.admission.genesis}`);
  if (existing) throw new Refused("currency_exists", `${prepared.currency} already exists`);
  const sent = await sendPreparedCurrency(rpc, prepared.instruction, founder);
  return { status: "created", currency: prepared.currency, mint: prepared.mint, founder: founder.address, genesis,
    signature: sent.signature, slot: sent.slot.toString(), feeLamports: sent.feeLamports.toString() };
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let result: { exitCode: number; output: Record<string, unknown> };
  try { result = { exitCode: 0, output: await createCurrency(process.argv.slice(2)) }; }
  catch (thrown) {
    result = thrown instanceof Refused
      ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
      : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
  }
  process.stdout.write(`${JSON.stringify({ version: 1, ...result.output })}\n`);
  process.exitCode = result.exitCode;
}

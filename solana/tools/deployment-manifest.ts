// Writes the worker's deployment manifest for a currency on a network: the prepared
// artifact's admission block plus the executable pins of the four programs. The mining
// and Gate pins are rebuilt from the local builds and the upgrade authority the deployer
// intends (`none` once final); the token and associated-token pins are recorded from the
// chain. It then runs the worker's own deployment admission on both RPC endpoints, so a
// manifest is written only when a worker would admit it. It signs and sends nothing.
import { parseArgs } from "node:util";
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { address } from "@solana/kit";
import { createWorkerRpc } from "../client/rpc.js";
import { admitNativeDeploymentV1, PROGRAM, TOKEN_GATE, type NativeDeploymentAdmissionV1 } from "../client/native-client.js";
import { deployedProgramPin, recordedPin } from "../client/network-deployment.js";
import { readPrepared } from "./create-currency.js";
import { Program } from "@anchor-lang/core";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { createdCurrencyAdmissionV1 } from "../client/deployment.js";

const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const USAGE = "usage: deployment-manifest.ts --artifact <prepared deployment JSON> --url <RPC URL> --second-url <RPC URL> "
  + "--mining-so <file> --gate-so <file> --upgrade-authority <address|none> [--out <manifest file>]";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}
const json = (value: unknown, space?: number) => JSON.stringify(value, (_, item: unknown) =>
  typeof item === "bigint" ? item.toString() : item, space);

async function manifest(argv: ReadonlyArray<string>) {
  let values;
  try {
    values = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
      artifact: { type: "string" }, url: { type: "string" }, "second-url": { type: "string" },
      "mining-so": { type: "string" }, "gate-so": { type: "string" }, "upgrade-authority": { type: "string" },
      out: { type: "string" } } }).values;
  } catch { throw new Refused("invalid_arguments", USAGE); }
  const { artifact, url, "second-url": secondUrl, "mining-so": miningSo, "gate-so": gateSo } = values;
  if (!artifact || !url || !secondUrl || url === secondUrl || !miningSo || !gateSo || !values["upgrade-authority"])
    throw new Refused("invalid_arguments", USAGE);
  let authority;
  try { authority = values["upgrade-authority"] === "none" ? null : address(values["upgrade-authority"]); }
  catch { throw new Refused("invalid_arguments", USAGE); }
  const prepared = await readPrepared(artifact) as Awaited<ReturnType<typeof readPrepared>> & {
    program: string; tokenGateProgram: string; tokenProgram: string;
    admission: Omit<NativeDeploymentAdmissionV1, "programs"> };
  if (prepared.program !== PROGRAM || prepared.tokenGateProgram !== TOKEN_GATE)
    throw new Refused("program_ids_differ", "the artifact was prepared for other program IDs than this source tree's");
  const rpc = createWorkerRpc(url);
  const read = async (file: string) => new Uint8Array(await readFile(file));
  const [mining, gate] = await Promise.all([deployedProgramPin(rpc, PROGRAM, await read(miningSo), authority),
    deployedProgramPin(rpc, TOKEN_GATE, await read(gateSo), authority)]).catch((thrown: unknown) => {
    throw new Refused("program_not_deployed", thrown instanceof Error ? thrown.message : String(thrown));
  });
  const strip = ({ deployedSlot: _, ...pin }: typeof mining) => pin;
  // The created currency, as finalized: its pin is the prepared one, or the same currency with
  // the earliest start create_currency anchored at its own clock (G-1).
  let immutableCurrencySha256: string;
  try {
    const created = await new Program<Solana>(idl as Solana, { rpc }).account.nativeCurrency
      .fetch(prepared.currency, { commitment: "finalized" });
    immutableCurrencySha256 = createdCurrencyAdmissionV1(prepared as never, created.data);
  } catch (thrown) {
    throw new Refused("currency_not_prepared", thrown instanceof Error ? thrown.message : String(thrown));
  }
  const result: NativeDeploymentAdmissionV1 = { ...prepared.admission, immutableCurrencySha256, programs: {
    mining: strip(mining), gate: strip(gate),
    token: await recordedPin(rpc, address(prepared.tokenProgram)), associated: await recordedPin(rpc, ASSOCIATED) } };
  const second = createWorkerRpc(secondUrl);
  let admitted;
  try {
    admitted = await admitNativeDeploymentV1({ rpc, currency: prepared.currency, deploymentAdmission: result,
      boundaryRpcs: [{ identity: url, rpc }, { identity: secondUrl, rpc: second }] });
  } catch (thrown) { throw new Refused("deployment_not_admitted", thrown instanceof Error ? thrown.message : String(thrown)); }
  if (values.out) await writeFile(values.out, `${json(result, 2)}\n`, { mode: 0o644 });
  return { status: "admitted", currency: prepared.currency, admittedSlot: admitted.minimumContextSlot.toString(),
    deployedSlots: { mining: mining.deployedSlot.toString(), gate: gate.deployedSlot.toString() },
    upgradeAuthority: authority, ...(values.out ? { manifestPath: resolve(values.out) } : { manifest: result }) };
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let result: { exitCode: number; output: Record<string, unknown> };
  try { result = { exitCode: 0, output: await manifest(process.argv.slice(2)) }; }
  catch (thrown) {
    result = thrown instanceof Refused
      ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message.slice(0, 500) } }
      : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
  }
  process.stdout.write(`${json({ version: 1, ...result.output })}\n`);
  process.exitCode = result.exitCode;
}

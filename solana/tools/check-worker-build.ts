import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { isDeepStrictEqual, parseArgs } from "node:util";

const UPGRADEABLE_LOADER = "BPFLoaderUpgradeab1e11111111111111111111111";
const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const OPTIONS = {
  deployment: { type: "string" }, manifest: { type: "string" },
  "mining-build": { type: "string" }, "gate-build": { type: "string" },
  "mining-code-space": { type: "string" }, "gate-code-space": { type: "string" },
  "mining-reference-idl": { type: "string" }, "gate-reference-idl": { type: "string" },
  "idl-only": { type: "boolean" },
} as const;

class Refused extends Error {}

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Refused(`${label} must be an object`);
  return value as Record<string, unknown>;
}
function text(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) throw new Refused(`${label} must be a nonempty string`);
  return value;
}
function codeSpace(value: string): number {
  if (!/^[1-9][0-9]*$/.test(value)) throw new Refused("code space must be a positive integer");
  const length = Number(value);
  if (!Number.isSafeInteger(length)) throw new Refused("code space is too large");
  return length;
}
async function json(path: string, label: string): Promise<Record<string, unknown>> {
  let value: unknown;
  try { value = JSON.parse(await readFile(path, "utf8")); }
  catch { throw new Refused(`${label} is missing or is not JSON`); }
  return record(value, label);
}
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
async function idl(path: string, label: string) {
  let bytes: Buffer;
  let value: unknown;
  try { bytes = await readFile(path); value = JSON.parse(bytes.toString("utf8")); }
  catch { throw new Refused(`${label} is missing or is not JSON`); }
  return { document: record(value, label), sha256: sha256(bytes) };
}

async function checkBuild(path: string, length: number, value: unknown, label: string) {
  const pin = record(value, `${label} pin`);
  const owner = text(pin.owner, `${label} loader`);
  if (owner !== UPGRADEABLE_LOADER) throw new Refused(`${label} loader is unsupported`);
  record(pin.programData, `${label} ProgramData pin`);
  const expected = text(pin.codeSha256, `${label} code pin`);
  if (!/^0x[0-9a-f]{64}$/.test(expected)) throw new Refused(`${label} code pin is invalid`);
  let build: Buffer;
  try { build = await readFile(path); }
  catch { throw new Refused(`${label} build cannot be read`); }
  if (build.length < 4 || !build.subarray(0, 4).equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46])))
    throw new Refused(`${label} build has no ELF magic`);
  if (length < build.length)
    throw new Refused(`${label} code space does not fit the build`);
  const hash = createHash("sha256").update(build);
  const zeroes = Buffer.alloc(64 * 1024);
  for (let remaining = length - build.length; remaining > 0;) {
    const size = Math.min(remaining, zeroes.length);
    hash.update(zeroes.subarray(0, size));
    remaining -= size;
  }
  if (`0x${hash.digest("hex")}` !== expected) throw new Refused(`${label} build does not match the code pin`);
  return { buildBytes: build.length, codeSpaceBytes: length, buildSha256: sha256(build), pinnedCodeSha256: expected };
}

async function check(argv: Array<string>) {
  let values;
  try { values = parseArgs({ args: argv, options: OPTIONS, strict: true, allowPositionals: false }).values; }
  catch { throw new Refused("invalid arguments"); }
  const miningReferencePath = values["mining-reference-idl"];
  const gateReferencePath = values["gate-reference-idl"];
  if ((miningReferencePath === undefined) !== (gateReferencePath === undefined))
    throw new Refused("both reference IDL paths are required together");
  const idlOnly = values["idl-only"] === true;
  if (idlOnly && miningReferencePath === undefined) throw new Refused("idl-only requires both reference IDL paths");
  if (idlOnly && (values.deployment !== undefined || values.manifest !== undefined
    || values["mining-build"] !== undefined || values["gate-build"] !== undefined
    || values["mining-code-space"] !== undefined || values["gate-code-space"] !== undefined))
    throw new Refused("idl-only cannot be combined with pin, build, or deployment arguments");
  const pinInputs = idlOnly ? undefined : {
    deploymentPath: text(values.deployment, "deployment path"),
    manifestPath: text(values.manifest, "manifest path"),
    miningPath: text(values["mining-build"], "mining build path"),
    gatePath: text(values["gate-build"], "Gate build path"),
    miningLength: codeSpace(text(values["mining-code-space"], "mining code space")),
    gateLength: codeSpace(text(values["gate-code-space"], "Gate code space")),
  };
  const [miningIdl, gateIdl] = await Promise.all([
    idl(join(ROOT, "idl/coremine.json"), "mining IDL"), idl(join(ROOT, "idl/token-gate.json"), "Gate IDL"),
  ]);
  let comparison: { idlComparison: "not_checked" } | {
    idlComparison: "matched"; referenceIdlSha256: { mining: string; gate: string };
  } = { idlComparison: "not_checked" };
  if (miningReferencePath !== undefined && gateReferencePath !== undefined) {
    const [miningReference, gateReference] = await Promise.all([
      idl(text(miningReferencePath, "mining reference IDL path"), "mining reference IDL"),
      idl(text(gateReferencePath, "Gate reference IDL path"), "Gate reference IDL"),
    ]);
    if (!isDeepStrictEqual(miningIdl.document, miningReference.document))
      throw new Refused("mining reference IDL differs from the worker IDL");
    if (!isDeepStrictEqual(gateIdl.document, gateReference.document))
      throw new Refused("Gate reference IDL differs from the worker IDL");
    comparison = { idlComparison: "matched", referenceIdlSha256: {
      mining: miningReference.sha256, gate: gateReference.sha256,
    } };
  }
  const idlSha256 = { mining: miningIdl.sha256, gate: gateIdl.sha256 };
  if (pinInputs === undefined) return { status: "matched" as const, mode: "idl-only" as const,
    buildPins: "not_checked" as const, idlSha256, ...comparison,
    abiCompatibility: "unverified", liveDeployment: "unverified" };
  const [deployment, manifest] = await Promise.all([
    json(pinInputs.deploymentPath, "deployment"), json(pinInputs.manifestPath, "manifest"),
  ]);
  if (deployment.version !== 1 || manifest.version !== 1) throw new Refused("deployment or manifest version differs");
  for (const [deploymentField, manifestField] of [["genesisHash", "genesis"], ["currency", "currency"],
    ["mint", "mint"], ["tokenProgram", "tokenProgram"]]) {
    if (text(deployment[deploymentField], deploymentField) !== text(manifest[manifestField], manifestField))
      throw new Refused(`deployment and manifest ${manifestField} differ`);
  }
  if (typeof deployment.decimals !== "number" || !Number.isInteger(deployment.decimals)
    || deployment.decimals < 0 || deployment.decimals > 19 || deployment.decimals !== manifest.decimals)
    throw new Refused("deployment and manifest decimals differ");
  if (text(deployment.miningProgram, "mining program") !== text(miningIdl.document.address, "mining IDL address")
    || text(deployment.gate, "Gate program") !== text(gateIdl.document.address, "Gate IDL address"))
    throw new Refused("deployment program IDs differ from the worker IDLs");
  const programs = record(manifest.programs, "manifest programs");
  const [mining, gate] = await Promise.all([
    checkBuild(pinInputs.miningPath, pinInputs.miningLength, programs.mining, "mining"),
    checkBuild(pinInputs.gatePath, pinInputs.gateLength, programs.gate, "Gate"),
  ]);
  return { status: "matched" as const, mode: "build-pins" as const, buildPins: "matched" as const, mining, gate,
    idlSha256, ...comparison,
    abiCompatibility: "unverified", liveDeployment: "unverified" };
}

export async function runCheckWorkerBuildV1(argv: Array<string>) {
  try { return { exitCode: 0, output: { version: 1, ...await check(argv) } }; }
  catch (thrown) {
    const refused = thrown instanceof Refused;
    return { exitCode: refused ? 2 : 1, output: { version: 1, status: refused ? "refused" as const : "failed" as const,
      detail: refused ? thrown.message : "unexpected error" } };
  }
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const result = await runCheckWorkerBuildV1(process.argv.slice(2));
  process.stdout.write(`${JSON.stringify(result.output)}\n`);
  process.exitCode = result.exitCode;
}

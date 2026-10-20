// Sets the mining and Gate program IDs in the source tree, the way Anchor's `keys sync`
// does for one program: the programs' declare_id!, the Gate's MINING_PROGRAM_ID, both
// IDLs (from which the client takes its program IDs), Anchor.toml and the test mine that
// impersonates the mining program. A network deploy
// with `solana program deploy` needs the keypair of each program address, so a deployer
// who does not hold the keypairs of the repository's IDs builds with IDs of their own.
//
// Every file must hold the current ID (read from the IDLs) exactly where expected, or
// nothing is written. It prints one JSON document. It signs and sends nothing.
import { parseArgs } from "node:util";
import { readFile, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { address } from "@solana/kit";

const USAGE = "usage: program-ids.ts --mining <address> --gate <address> [--root <solana directory>]";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}

/** Where each ID appears, and how many times, in a tree that builds and runs. */
const LOCATIONS: ReadonlyArray<{ file: string; mining: number; gate: number }> = [
  { file: "programs/solana/src/lib.rs", mining: 1, gate: 0 },
  { file: "programs/token-gate/src/lib.rs", mining: 1, gate: 1 },
  { file: "idl/coremine.json", mining: 1, gate: 0 },
  { file: "idl/coremine.ts", mining: 1, gate: 0 },
  { file: "idl/token-gate.json", mining: 0, gate: 1 },
  { file: "idl/token-gate.ts", mining: 0, gate: 1 },
  { file: "Anchor.toml", mining: 1, gate: 1 },
  // The adversarial test mine impersonates the mining program's ID in its own test bank.
  { file: "test-programs/faulty-mine/src/lib.rs", mining: 1, gate: 0 },
];

function options(argv: ReadonlyArray<string>) {
  let parsed;
  try {
    parsed = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false,
      options: { mining: { type: "string" }, gate: { type: "string" }, root: { type: "string" } } });
  } catch { throw new Refused("invalid_arguments", USAGE); }
  const { mining, gate, root } = parsed.values;
  if (mining === undefined || gate === undefined || mining === gate) throw new Refused("invalid_arguments", USAGE);
  try { address(mining); address(gate); } catch { throw new Refused("invalid_arguments", USAGE); }
  return { mining, gate, root: resolve(root ?? dirname(dirname(fileURLToPath(import.meta.url)))) };
}

const count = (text: string, item: string) => text.split(item).length - 1;

async function setProgramIds(argv: ReadonlyArray<string>) {
  const wanted = options(argv);
  const current = async (file: string) => {
    try { return address(JSON.parse(await readFile(join(wanted.root, file), "utf8")).address); }
    catch { throw new Refused("unexpected_source", `${file} holds no program address`); }
  };
  const from = { mining: await current("idl/coremine.json"), gate: await current("idl/token-gate.json") };
  const updates = [];
  for (const location of LOCATIONS) {
    const path = join(wanted.root, location.file);
    let text: string;
    try { text = await readFile(path, "utf8"); }
    catch { throw new Refused("unexpected_source", `${location.file} is missing`); }
    if (count(text, from.mining) !== location.mining || count(text, from.gate) !== location.gate)
      throw new Refused("unexpected_source",
        `${location.file} does not hold the current mining and Gate IDs exactly where expected`);
    updates.push({ path, file: location.file,
      text: text.replaceAll(from.mining, wanted.mining).replaceAll(from.gate, wanted.gate) });
  }
  // Written only once every file has been checked.
  for (const update of updates) await writeFile(update.path, update.text);
  return { status: "updated", root: wanted.root, mining: { from: from.mining, to: wanted.mining },
    gate: { from: from.gate, to: wanted.gate }, files: updates.map((update) => update.file) };
}

let result: { exitCode: number; output: Record<string, unknown> };
try { result = { exitCode: 0, output: await setProgramIds(process.argv.slice(2)) }; }
catch (thrown) {
  result = thrown instanceof Refused
    ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
    : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 300) } };
}
process.stdout.write(`${JSON.stringify({ version: 1, ...result.output })}\n`);
process.exitCode = result.exitCode;

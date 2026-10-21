// Writes a profile whose total supply is split half and half: a team allocation, issued once
// through the Gate's creation-time airdrop, and the unchanged public mining schedule. The
// allocation is one Merkle leaf that pays the whole ceiling to the team wallet, so the root is
// that leaf (position 0, an empty path), and the ceiling equals the mined lifetime. The leaf
// binds this source tree's program IDs, the founder, identity and genesis, so run it on the
// tree (and with the founder and genesis) the currency will be created with. It signs nothing.
//   node --import tsx tools/team-allocation.ts --profile <in> --team <address> --out <profile>
import { parseArgs } from "node:util";
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { address, getBase58Encoder, type Address } from "@solana/kit";
import { prepareNativeDeployment } from "../client/deployment.js";
import { airdropLeafV3 } from "../client/airdrop-v3.js";
import { PROGRAM, TOKEN_GATE } from "../client/admitted-deployment.js";

const USAGE = "usage: team-allocation.ts --profile <profile JSON> --team <address> --out <profile JSON>";
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}

/** The 50/50 profile of `input` for `team`, and the single allocation its root commits to. */
export async function teamAllocationProfileV1(input: Record<string, unknown>, team: Address) {
  // The mined lifetime and the addresses do not depend on the allocation: prepare without one.
  const plain = await prepareNativeDeployment({ ...input, airdropCeiling: "0", airdropRoot: `0x${"00".repeat(32)}` });
  const amount = BigInt(plain.units.minedLifetime);
  const leaf = airdropLeafV3({ genesis: new Uint8Array(getBase58Encoder().encode(String(input.genesis))),
    miningProgram: PROGRAM, tokenGateProgram: TOKEN_GATE, currency: plain.currency, mint: plain.mint,
    decimals: plain.units.decimals }, team, amount);
  const profile = { ...input, airdropCeiling: amount.toString(), airdropRoot: `0x${Buffer.from(leaf).toString("hex")}` };
  const prepared = await prepareNativeDeployment(profile);
  if (prepared.currency !== plain.currency || prepared.units.airdropCeiling !== prepared.units.minedLifetime)
    throw new Error("the allocation changed the currency or the split");
  return { profile, allocation: { recipient: team, amount: amount.toString(), position: "0", path: [] as Array<string>,
    currency: prepared.currency, mint: prepared.mint } };
}

async function main(argv: ReadonlyArray<string>) {
  let values;
  try {
    values = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false,
      options: { profile: { type: "string" }, team: { type: "string" }, out: { type: "string" } } }).values;
  } catch { throw new Refused("invalid_arguments", USAGE); }
  if (!values.profile || !values.team || !values.out) throw new Refused("invalid_arguments", USAGE);
  let team: Address;
  try { team = address(values.team); } catch { throw new Refused("invalid_arguments", "--team must be a Solana address"); }
  let input: Record<string, unknown>;
  try { input = JSON.parse(await readFile(values.profile, "utf8")); }
  catch { throw new Refused("invalid_profile", "the profile is missing or is not JSON"); }
  const { profile, allocation } = await teamAllocationProfileV1(input, team);
  await writeFile(values.out, `${JSON.stringify(profile, null, 2)}\n`, { mode: 0o644 });
  return { status: "written", program: PROGRAM, tokenGateProgram: TOKEN_GATE, profile: resolve(values.out), allocation };
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let result: { exitCode: number; output: Record<string, unknown> };
  try { result = { exitCode: 0, output: await main(process.argv.slice(2)) }; }
  catch (thrown) {
    result = thrown instanceof Refused
      ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
      : { exitCode: 1, output: { status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
  }
  process.stdout.write(`${JSON.stringify({ version: 1, ...result.output })}\n`);
  process.exitCode = result.exitCode;
}

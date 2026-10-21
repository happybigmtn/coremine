// The r3 split: a profile's team allocation is a single airdrop leaf paying the whole ceiling,
// and the ceiling equals the mined lifetime, so the team holds half of the total supply.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { address, getBase58Encoder } from "@solana/kit";
import example from "../configs/example-local-profile.json" with { type: "json" };
import { prepareNativeDeployment } from "../client/deployment.js";
import { airdropLeafV3 } from "../client/airdrop-v3.js";
import { PROGRAM, TOKEN_GATE } from "../client/admitted-deployment.js";
import { teamAllocationProfileV1 } from "../tools/team-allocation.js";

const TEAM = address("4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT");

test("a team allocation profile mints half the total supply to one leaf, the team wallet", async () => {
  const split = await teamAllocationProfileV1({ ...example, airdropCeiling: "0" }, TEAM);
  const prepared = await prepareNativeDeployment(split.profile);
  assert.equal(prepared.units.airdropCeiling, prepared.units.minedLifetime);
  assert.equal(BigInt(prepared.units.combinedCeiling), 2n * BigInt(prepared.units.minedLifetime));
  assert.deepEqual(split.allocation, { recipient: TEAM, amount: prepared.units.minedLifetime, position: "0", path: [],
    currency: prepared.currency, mint: prepared.mint });
  // A single leaf is its own root: position 0, an empty path.
  const leaf = airdropLeafV3({ genesis: new Uint8Array(getBase58Encoder().encode(example.genesis)), miningProgram: PROGRAM,
    tokenGateProgram: TOKEN_GATE, currency: prepared.currency, mint: prepared.mint, decimals: 6 }, TEAM,
  BigInt(prepared.units.minedLifetime));
  assert.equal(prepared.airdropRoot, `0x${Buffer.from(leaf).toString("hex")}`);
  // Everything but the allocation is the input profile: the public schedule is unchanged.
  const { airdropCeiling: _c, airdropRoot: _r, ...rest } = split.profile;
  const { airdropCeiling: _c0, airdropRoot: _r0, ...original } = example;
  assert.deepEqual(rest, original);
});

test("team-allocation.ts writes the profile and refuses a bad team address", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-team-"));
  const input = join(directory, "in.json");
  await writeFile(input, JSON.stringify(example));
  const run = (...args: Array<string>) => spawnSync(process.execPath, ["--import", "tsx", "tools/team-allocation.ts", ...args],
    { encoding: "utf8" });
  const ok = run("--profile", input, "--team", TEAM, "--out", join(directory, "out.json"));
  assert.equal(ok.status, 0, ok.stderr);
  const printed = JSON.parse(ok.stdout);
  assert.equal(printed.status, "written");
  const written = JSON.parse(await readFile(join(directory, "out.json"), "utf8"));
  assert.equal(written.airdropCeiling, printed.allocation.amount);
  const bad = run("--profile", input, "--team", "not-an-address", "--out", join(directory, "bad.json"));
  assert.equal(bad.status, 2);
  assert.equal(JSON.parse(bad.stdout).reason, "invalid_arguments");
});

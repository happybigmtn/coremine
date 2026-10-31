import assert from "node:assert/strict";
import { readFile, realpath, unlink, writeFile } from "node:fs/promises";
import { dirname, isAbsolute, join } from "node:path";
import { runCheckWorkerBuildV1 } from "../tools/check-worker-build.js";

type BuildConfig = { sbfDir: string; idlDir: string; resultDir: string; minerDir: string };
type BuiltProgram = { program: string; artifact?: string; codeBase64: string };
type ManifestFields = { version: number; genesis: string; currency: string; mint: string; tokenProgram: string; decimals: number };

export function workerBuildConfig(env: Record<string, string | undefined>): BuildConfig | undefined {
  const { COREMINE_TEST_SBF_DIR: sbfDir, COREMINE_TEST_IDL_DIR: idlDir,
    COREMINE_TEST_RESULT_DIR: resultDir, COREMINE_TEST_MINER_DIR: minerDir } = env;
  if (sbfDir === undefined && idlDir === undefined && resultDir === undefined) return undefined;
  for (const [name, dir] of Object.entries({ sbfDir, idlDir, resultDir, minerDir }))
    assert.ok(dir && isAbsolute(dir), `${name} must be an absolute path when checking the worker build`);
  assert.ok(sbfDir && idlDir && resultDir && minerDir);
  return { sbfDir, idlDir, resultDir, minerDir };
}

export async function checkWorkerBuildFixture({ config, manifestPath, manifest, programs }: {
  config: BuildConfig; manifestPath: string; manifest: ManifestFields;
  programs: { mining: BuiltProgram; gate: BuiltProgram };
}) {
  const artifactDir = await realpath(config.sbfDir);
  const mining = join(artifactDir, "solana.so");
  const gate = join(artifactDir, "coremine_token_gate.so");
  assert.equal(programs.mining.artifact, mining, "Mine artifact must be the one installed in the fixture");
  assert.equal(programs.gate.artifact, gate, "Gate artifact must be the one installed in the fixture");
  const deploymentPath = join(dirname(manifestPath), "build-check-deployment.json");
  const deployment = { version: manifest.version, genesisHash: manifest.genesis, currency: manifest.currency,
    mint: manifest.mint, tokenProgram: manifest.tokenProgram, decimals: manifest.decimals,
    miningProgram: programs.mining.program, gate: programs.gate.program };
  await writeFile(deploymentPath, JSON.stringify(deployment), { mode: 0o600, flag: "wx" });
  try {
    const result = await runCheckWorkerBuildV1([
      "--deployment", deploymentPath, "--manifest", manifestPath,
      "--mining-build", mining, "--gate-build", gate,
      "--mining-code-space", String(Buffer.from(programs.mining.codeBase64, "base64").length),
      "--gate-code-space", String(Buffer.from(programs.gate.codeBase64, "base64").length),
      "--mining-reference-idl", join(config.idlDir, "coremine.json"),
      "--gate-reference-idl", join(config.idlDir, "token-gate.json"),
    ]);
    if (result.exitCode !== 0 || result.output.status !== "matched" || result.output.mode !== "build-pins"
      || result.output.buildPins !== "matched" || result.output.idlComparison !== "matched")
      throw new Error(`worker build check failed: ${JSON.stringify(result.output)}`);
    await writeFile(join(config.resultDir, "worker-build-check.json"), JSON.stringify(result.output),
      { mode: 0o600, flag: "wx" });
    return result.output;
  } finally {
    await unlink(deploymentPath);
  }
}

export async function assertWorkerManifestMatches(checkedPath: string, workerPath: string) {
  const [checked, selected] = await Promise.all([checkedPath, workerPath].map(async (path) =>
    JSON.parse(await readFile(path, "utf8"))));
  assert.deepEqual(selected, checked, "worker must use the checked admission manifest");
}

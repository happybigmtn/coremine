import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { assertWorkerManifestMatches, checkWorkerBuildFixture, workerBuildConfig } from "./native_worker_build_check.js";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const mining = Buffer.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 3, 4]);
const gate = Buffer.from([0x7f, 0x45, 0x4c, 0x46, 5, 6, 7]);
const pin = (bytes: Buffer) => `0x${createHash("sha256").update(bytes).digest("hex")}`;

async function fixture() {
  const directory = await mkdtemp(join(tmpdir(), "coremine-worker-build-"));
  const sbfDir = join(directory, "sbf"), idlDir = join(directory, "idl"), resultDir = join(directory, "result");
  const minerDir = join(directory, "miner"), workerDir = join(directory, "worker");
  await Promise.all([sbfDir, idlDir, resultDir, minerDir, workerDir].map((path) => mkdir(path)));
  const miningPath = join(sbfDir, "solana.so"), gatePath = join(sbfDir, "coremine_token_gate.so");
  const manifestPath = join(workerDir, "deployment.json");
  const resultPath = join(resultDir, "worker-build-check.json");
  const miningIdl = JSON.parse(await readFile(join(root, "idl/coremine.json"), "utf8"));
  const gateIdl = JSON.parse(await readFile(join(root, "idl/token-gate.json"), "utf8"));
  const miningCode = Buffer.concat([mining, Buffer.alloc(4)]);
  const programs = {
    mining: { program: miningIdl.address, artifact: miningPath, codeBase64: miningCode.toString("base64") },
    gate: { program: gateIdl.address, artifact: gatePath, codeBase64: gate.toString("base64") },
  };
  const loader = "BPFLoaderUpgradeab1e11111111111111111111111";
  const manifest = { version: 1, genesis: "local-genesis", currency: "local-currency", mint: "local-mint",
    tokenProgram: "local-token", decimals: 6, programs: {
      mining: { owner: loader, programData: {}, codeSha256: pin(miningCode) },
      gate: { owner: loader, programData: {}, codeSha256: pin(gate) },
    } };
  await Promise.all([
    writeFile(miningPath, mining), writeFile(gatePath, gate), writeFile(manifestPath, JSON.stringify(manifest)),
    copyFile(join(root, "idl/coremine.json"), join(idlDir, "coremine.json")),
    copyFile(join(root, "idl/token-gate.json"), join(idlDir, "token-gate.json")),
  ]);
  return { directory, config: { sbfDir, idlDir, resultDir, minerDir }, programs, manifest, manifestPath,
    miningPath, gatePath, resultPath, workerDir };
}

test("build checking requires the complete absolute configuration", () => {
  assert.equal(workerBuildConfig({}), undefined);
  assert.equal(workerBuildConfig({ COREMINE_TEST_MINER_DIR: "/local/miner" }), undefined);
  const env = { COREMINE_TEST_SBF_DIR: "/local/sbf", COREMINE_TEST_IDL_DIR: "/local/idl",
    COREMINE_TEST_RESULT_DIR: "/local/result", COREMINE_TEST_MINER_DIR: "/local/miner" };
  assert.deepEqual(workerBuildConfig(env), { sbfDir: "/local/sbf", idlDir: "/local/idl",
    resultDir: "/local/result", minerDir: "/local/miner" });
  for (const name of Object.keys(env)) {
    assert.throws(() => workerBuildConfig({ ...env, [name]: undefined }));
    assert.throws(() => workerBuildConfig({ ...env, [name]: "relative" }));
    assert.throws(() => workerBuildConfig({ ...env, [name]: "" }));
  }
});

test("the fixture checks installed code space and IDLs before writing one fresh result", async () => {
  const item = await fixture();
  try {
    const output = await checkWorkerBuildFixture(item);
    assert.equal(output.status, "matched");
    assert.equal(output.buildPins, "matched");
    assert.equal(output.idlComparison, "matched");
    assert.equal(output.mining.codeSpaceBytes, 12);
    assert.equal(output.gate.codeSpaceBytes, 7);
    assert.deepEqual(JSON.parse(await readFile(item.resultPath, "utf8")), output);
    await assert.rejects(checkWorkerBuildFixture(item), { code: "EEXIST" });
    assert.deepEqual(JSON.parse(await readFile(item.resultPath, "utf8")), output);
    await assert.rejects(readFile(join(item.workerDir, "build-check-deployment.json")), { code: "ENOENT" });
  } finally { await rm(item.directory, { recursive: true, force: true }); }
});

test("bad artifacts, code space, IDs, and IDLs never publish a result", async () => {
  for (const mutation of ["mining elf", "gate elf", "missing elf", "code space", "pin", "program ID", "IDL", "missing IDL", "artifact path"]) {
    const item = await fixture();
    try {
      switch (mutation) {
        case "mining elf": await writeFile(item.miningPath, Buffer.from("wrong")); break;
        case "gate elf": await writeFile(item.gatePath, Buffer.from("wrong")); break;
        case "missing elf": await rm(item.gatePath); break;
        case "code space": item.programs.mining.codeBase64 = mining.toString("base64"); break;
        case "pin":
          item.manifest.programs.mining.codeSha256 = pin(Buffer.from("wrong"));
          await writeFile(item.manifestPath, JSON.stringify(item.manifest));
          break;
        case "program ID": item.programs.mining.program = "wrong-program"; break;
        case "IDL": await writeFile(join(item.config.idlDir, "token-gate.json"), "{}"); break;
        case "missing IDL": await rm(join(item.config.idlDir, "coremine.json")); break;
        case "artifact path": item.programs.gate.artifact = item.miningPath; break;
      }
      await assert.rejects(checkWorkerBuildFixture(item), mutation);
      await assert.rejects(readFile(item.resultPath), { code: "ENOENT" }, mutation);
      await assert.rejects(readFile(join(item.workerDir, "build-check-deployment.json")), { code: "ENOENT" }, mutation);
    } finally { await rm(item.directory, { recursive: true, force: true }); }
  }
});

test("the successful worker must use the complete checked manifest", async () => {
  const item = await fixture();
  try {
    const selected = join(item.workerDir, "mining-deployment.json");
    await copyFile(item.manifestPath, selected);
    await assertWorkerManifestMatches(item.manifestPath, selected);
    item.manifest.programs.mining.codeSha256 = pin(Buffer.from("different"));
    await writeFile(selected, JSON.stringify(item.manifest));
    await assert.rejects(assertWorkerManifestMatches(item.manifestPath, selected));
    item.manifest.programs.mining.codeSha256 = pin(Buffer.concat([mining, Buffer.alloc(4)]));
    item.manifest.currency = "different-currency";
    await writeFile(selected, JSON.stringify(item.manifest));
    await assert.rejects(assertWorkerManifestMatches(item.manifestPath, selected));
  } finally { await rm(item.directory, { recursive: true, force: true }); }
});

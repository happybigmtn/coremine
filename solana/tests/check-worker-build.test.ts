import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { runCheckWorkerBuildV1 } from "../tools/check-worker-build.js";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));
const miningBuildFixture = Buffer.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 3, 4, 5]);
const gateBuildFixture = Buffer.from([0x7f, 0x45, 0x4c, 0x46, 6, 7, 8]);
const fixtureCodePin = (code: Buffer, length: number) =>
  `0x${createHash("sha256").update(Buffer.concat([code, Buffer.alloc(length - code.length)])).digest("hex")}`;

async function fixture() {
  const root = await mkdtemp(join(tmpdir(), "coremine-build-pin-"));
  const deployment = JSON.parse(await readFile(join(solana, "deployments/devnet-r2.json"), "utf8"));
  const manifest = JSON.parse(await readFile(join(solana, "deployments/devnet-r2-manifest.json"), "utf8"));
  manifest.programs.mining.codeSha256 = fixtureCodePin(miningBuildFixture, 13);
  manifest.programs.gate.codeSha256 = fixtureCodePin(gateBuildFixture, 7);
  const files = {
    deployment: join(root, "deployment.json"), manifest: join(root, "manifest.json"),
    mining: join(root, "mining.so"), gate: join(root, "gate.so"),
    miningReference: join(root, "mining-reference.json"), gateReference: join(root, "gate-reference.json"),
  };
  await Promise.all([
    writeFile(files.deployment, JSON.stringify(deployment)), writeFile(files.manifest, JSON.stringify(manifest)),
    writeFile(files.mining, miningBuildFixture), writeFile(files.gate, gateBuildFixture),
    writeFile(files.miningReference, await readFile(join(solana, "idl/coremine.json"))),
    writeFile(files.gateReference, await readFile(join(solana, "idl/token-gate.json"))),
  ]);
  const args = ["--deployment", files.deployment, "--manifest", files.manifest, "--mining-build", files.mining,
    "--gate-build", files.gate, "--mining-code-space", "13", "--gate-code-space", "7"];
  const referenceArgs = ["--mining-reference-idl", files.miningReference, "--gate-reference-idl", files.gateReference];
  return { root, deployment, manifest, files, args, referenceArgs };
}

test("offline check matches synthetic padded build fixtures and records the unverified ABI boundary", async () => {
  const item = await fixture();
  try {
    const result = await runCheckWorkerBuildV1(item.args);
    assert.equal(result.exitCode, 0, JSON.stringify(result.output));
    assert.equal(result.output.status, "matched");
    if (result.output.status !== "matched" || result.output.mode !== "build-pins") assert.fail(JSON.stringify(result.output));
    assert.equal(result.output.buildPins, "matched");
    assert.equal(result.output.idlComparison, "not_checked");
    assert.deepEqual(result.output.idlSha256, {
      mining: `0x${createHash("sha256").update(await readFile(join(solana, "idl/coremine.json"))).digest("hex")}`,
      gate: `0x${createHash("sha256").update(await readFile(join(solana, "idl/token-gate.json"))).digest("hex")}`,
    });
    assert.equal(result.output.abiCompatibility, "unverified");
    assert.equal(result.output.liveDeployment, "unverified");
    assert.deepEqual(result.output.mining, { buildBytes: 9, codeSpaceBytes: 13,
      buildSha256: fixtureCodePin(miningBuildFixture, 9), pinnedCodeSha256: fixtureCodePin(miningBuildFixture, 13) });
    assert.deepEqual(result.output.gate, { buildBytes: 7, codeSpaceBytes: 7,
      buildSha256: fixtureCodePin(gateBuildFixture, 7), pinnedCodeSha256: fixtureCodePin(gateBuildFixture, 7) });
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("the check refuses changed code, wrong padding, and missing ELF magic", async () => {
  const item = await fixture();
  try {
    await writeFile(item.files.mining, Buffer.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 3, 4, 6]));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
    await writeFile(item.files.mining, miningBuildFixture);
    const wrongSize = item.args.slice(); wrongSize[wrongSize.indexOf("--mining-code-space") + 1] = "12";
    assert.equal((await runCheckWorkerBuildV1(wrongSize)).exitCode, 2);
    const tooSmall = item.args.slice(); tooSmall[tooSmall.indexOf("--mining-code-space") + 1] = "8";
    assert.equal((await runCheckWorkerBuildV1(tooSmall)).exitCode, 2);
    await writeFile(item.files.gate, Buffer.from([0x7f, 0x45, 0x4c, 0x46, 6, 7, 9]));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
    await writeFile(item.files.gate, Buffer.from("not-elf"));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("the check refuses mismatched deployment fields, invalid pins, and unsupported loaders", async () => {
  const item = await fixture();
  try {
    item.deployment.gate = item.deployment.miningProgram;
    await writeFile(item.files.deployment, JSON.stringify(item.deployment));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
    item.deployment.gate = JSON.parse(await readFile(join(solana, "deployments/devnet-r2.json"), "utf8")).gate;
    item.deployment.mint = item.deployment.currency;
    await writeFile(item.files.deployment, JSON.stringify(item.deployment));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
    item.deployment.mint = item.manifest.mint;
    await writeFile(item.files.deployment, JSON.stringify(item.deployment));
    item.manifest.programs.mining.codeSha256 = "0x1234";
    await writeFile(item.files.manifest, JSON.stringify(item.manifest));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
    item.manifest.programs.mining.codeSha256 = fixtureCodePin(miningBuildFixture, 13);
    item.manifest.programs.mining.owner = "unsupported-loader";
    await writeFile(item.files.manifest, JSON.stringify(item.manifest));
    assert.equal((await runCheckWorkerBuildV1(item.args)).exitCode, 2);
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("the historical r2 pin refuses unrelated local builds", async () => {
  const item = await fixture();
  try {
    const args = item.args.slice();
    args[args.indexOf("--manifest") + 1] = join(solana, "deployments/devnet-r2-manifest.json");
    args[args.indexOf("--mining-code-space") + 1] = "682456";
    args[args.indexOf("--gate-code-space") + 1] = "127264";
    const result = await runCheckWorkerBuildV1(args);
    assert.equal(result.exitCode, 2);
    assert.equal(result.output.status, "refused");
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("IDL-only compares whole worker IDLs regardless of object order and formatting", async () => {
  const item = await fixture();
  try {
    for (const path of [item.files.miningReference, item.files.gateReference]) {
      const document = JSON.parse(await readFile(path, "utf8"));
      await writeFile(path, `${JSON.stringify(document, (_key, value) =>
        value !== null && typeof value === "object" && !Array.isArray(value)
          ? Object.fromEntries(Object.entries(value).reverse()) : value, 4)}\n`);
    }
    await Promise.all([item.files.deployment, item.files.manifest, item.files.mining, item.files.gate]
      .map((path) => rm(path)));
    const result = await runCheckWorkerBuildV1(["--idl-only", ...item.referenceArgs]);
    assert.equal(result.exitCode, 0, JSON.stringify(result.output));
    if (result.output.status !== "matched" || result.output.mode !== "idl-only") assert.fail(JSON.stringify(result.output));
    assert.equal(result.output.buildPins, "not_checked");
    assert.equal(result.output.idlComparison, "matched");
    if (result.output.idlComparison !== "matched") assert.fail(JSON.stringify(result.output));
    assert.equal(result.output.abiCompatibility, "unverified");
    assert.equal(result.output.liveDeployment, "unverified");
    assert.deepEqual(result.output.idlSha256, {
      mining: `0x${createHash("sha256").update(await readFile(join(solana, "idl/coremine.json"))).digest("hex")}`,
      gate: `0x${createHash("sha256").update(await readFile(join(solana, "idl/token-gate.json"))).digest("hex")}`,
    });
    assert.deepEqual(result.output.referenceIdlSha256, {
      mining: `0x${createHash("sha256").update(await readFile(item.files.miningReference)).digest("hex")}`,
      gate: `0x${createHash("sha256").update(await readFile(item.files.gateReference)).digest("hex")}`,
    });
    assert.notEqual(result.output.idlSha256.mining, result.output.referenceIdlSha256.mining);
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

type TestIdl = {
  instructions: Array<{ discriminator: Array<number>; accounts: Array<{ writable?: boolean; signer?: boolean; docs?: Array<string> }> }>;
  accounts: Array<{ name: string }>;
  types: Array<{ name: string; type: { fields: Array<unknown> } }>;
  metadata: Record<string, unknown>;
  [key: string]: unknown;
};

test("IDL comparison refuses differences anywhere in either complete document", async () => {
  const item = await fixture();
  try {
    const originalMining = await readFile(item.files.miningReference, "utf8");
    const originalGate = await readFile(item.files.gateReference, "utf8");
    const mutations: Array<{ label: string; target: "mining" | "gate"; change: (document: TestIdl) => void }> = [
      { label: "instruction discriminator", target: "mining", change: (document) => { document.instructions[0].discriminator[0] ^= 1; } },
      { label: "instruction account order", target: "mining", change: (document) => { document.instructions[0].accounts.reverse(); } },
      { label: "instruction writable flag", target: "mining", change: (document) => { document.instructions[0].accounts[0].writable = false; } },
      { label: "instruction signer flag", target: "mining", change: (document) => { document.instructions[0].accounts[0].signer = false; } },
      { label: "account type layout", target: "mining", change: (document) => {
        const account = document.types.find((type) => type.name === document.accounts[0].name);
        assert.ok(account);
        account.type.fields.reverse();
      } },
      { label: "documentation", target: "mining", change: (document) => { document.instructions[0].accounts[9].docs = ["different"]; } },
      { label: "metadata", target: "mining", change: (document) => { document.metadata.version = "different"; } },
      { label: "unknown field", target: "mining", change: (document) => { document.extra = "different"; } },
      { label: "Gate discriminator", target: "gate", change: (document) => { document.instructions[0].discriminator[0] ^= 1; } },
    ];
    for (const mutation of mutations) {
      const document: TestIdl = JSON.parse(mutation.target === "mining" ? originalMining : originalGate);
      mutation.change(document);
      const path = mutation.target === "mining" ? item.files.miningReference : item.files.gateReference;
      await writeFile(path, JSON.stringify(document));
      const result = await runCheckWorkerBuildV1(["--idl-only", ...item.referenceArgs]);
      assert.equal(result.exitCode, 2, mutation.label);
      if (result.output.status !== "refused") assert.fail(JSON.stringify(result.output));
      assert.equal(result.output.detail, `${mutation.target === "mining" ? "mining" : "Gate"} reference IDL differs from the worker IDL`);
      await writeFile(path, mutation.target === "mining" ? originalMining : originalGate);
    }
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("IDL options require a valid pair and IDL-only refuses pin arguments", async () => {
  const item = await fixture();
  try {
    for (const args of [[], ["--mining-reference-idl", item.files.miningReference],
      ["--gate-reference-idl", item.files.gateReference]]) {
      assert.equal((await runCheckWorkerBuildV1(["--idl-only", ...args])).exitCode, 2);
    }
    for (const args of [["--mining-reference-idl", item.files.miningReference],
      ["--gate-reference-idl", item.files.gateReference]]) {
      assert.equal((await runCheckWorkerBuildV1([...item.args, ...args])).exitCode, 2);
    }
    for (const flag of ["--deployment", "--manifest", "--mining-build", "--gate-build",
      "--mining-code-space", "--gate-code-space"]) {
      const result = await runCheckWorkerBuildV1(["--idl-only", ...item.referenceArgs, flag, "unused"]);
      assert.equal(result.exitCode, 2, flag);
      if (result.output.status !== "refused") assert.fail(JSON.stringify(result.output));
      assert.equal(result.output.detail, "idl-only cannot be combined with pin, build, or deployment arguments");
    }
    for (const reference of [
      { path: item.files.miningReference, workerPath: join(solana, "idl/coremine.json"), label: "mining" },
      { path: item.files.gateReference, workerPath: join(solana, "idl/token-gate.json"), label: "Gate" },
    ]) {
      for (const content of ["not JSON", "null", "[]", '"a string"']) {
        await writeFile(reference.path, content);
        const result = await runCheckWorkerBuildV1(["--idl-only", ...item.referenceArgs]);
        assert.equal(result.exitCode, 2, `${reference.label}: ${content}`);
        if (result.output.status !== "refused") assert.fail(JSON.stringify(result.output));
        assert.ok([`${reference.label} reference IDL is missing or is not JSON`, `${reference.label} reference IDL must be an object`]
          .includes(result.output.detail));
      }
      await rm(reference.path);
      const missing = await runCheckWorkerBuildV1(["--idl-only", ...item.referenceArgs]);
      assert.equal(missing.exitCode, 2);
      if (missing.output.status !== "refused") assert.fail(JSON.stringify(missing.output));
      assert.equal(missing.output.detail, `${reference.label} reference IDL is missing or is not JSON`);
      await writeFile(reference.path, await readFile(reference.workerPath));
    }
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

test("combined mode requires both synthetic build pins and both reference IDLs to match", async () => {
  const item = await fixture();
  try {
    const args = [...item.args, ...item.referenceArgs];
    const result = await runCheckWorkerBuildV1(args);
    assert.equal(result.exitCode, 0, JSON.stringify(result.output));
    if (result.output.status !== "matched" || result.output.mode !== "build-pins") assert.fail(JSON.stringify(result.output));
    assert.equal(result.output.buildPins, "matched");
    assert.equal(result.output.idlComparison, "matched");
    if (result.output.idlComparison !== "matched") assert.fail(JSON.stringify(result.output));
    assert.deepEqual(result.output.referenceIdlSha256, result.output.idlSha256);
    assert.equal(result.output.abiCompatibility, "unverified");
    assert.equal(result.output.liveDeployment, "unverified");
    await writeFile(item.files.gateReference, "{}");
    assert.equal((await runCheckWorkerBuildV1(args)).exitCode, 2);
    await writeFile(item.files.gateReference, await readFile(join(solana, "idl/token-gate.json")));
    await writeFile(item.files.mining, Buffer.from("not-elf"));
    assert.equal((await runCheckWorkerBuildV1(args)).exitCode, 2);
  } finally { await rm(item.root, { recursive: true, force: true }); }
});

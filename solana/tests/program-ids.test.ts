// The program ID command sets the mining and Gate program IDs everywhere a build and the
// client read them (Anchor's `keys sync`, for both programs at once), or changes nothing.
import test from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));
const FILES = ["Anchor.toml", "programs/solana/src/lib.rs", "programs/token-gate/src/lib.rs",
  "idl/coremine.json", "idl/coremine.ts", "idl/token-gate.json", "idl/token-gate.ts", "client/native-client.ts",
  "test-programs/faulty-mine/src/lib.rs"];
// This tree's own IDs (the repository's, or a deploy branch's), read from its IDLs.
const MINING = JSON.parse(await readFile(join(solana, "idl/coremine.json"), "utf8")).address as string;
const GATE = JSON.parse(await readFile(join(solana, "idl/token-gate.json"), "utf8")).address as string;
// Two valid addresses that belong to no deployment.
const NEW_MINING = "EcqoftDA3dLD1N9Xr8nwdTyF5DQm8ZYmY4FFvZNtX2tR";
const NEW_GATE = "6g8HvUFfyCBJE7zPGxSBQkMqqTLnRBqGAxEJ4bsNdA3B";

function programIds(argv: Array<string>) {
  return new Promise<{ code: number; output: Record<string, unknown> }>((resolve, reject) => {
    execFile(process.execPath, ["--import", "tsx", "tools/program-ids.ts", ...argv], { cwd: solana }, (error, stdout) => {
      if (error && typeof error.code !== "number") return reject(error);
      assert.equal(stdout.trim().split("\n").length, 1, `one JSON document: ${stdout}`);
      resolve({ code: error ? Number(error.code) : 0, output: JSON.parse(stdout) as Record<string, unknown> });
    });
  });
}

async function tree() {
  const root = await mkdtemp(join(tmpdir(), "coremine-program-ids-"));
  for (const file of FILES) await cp(join(solana, file), join(root, file), { recursive: true });
  const read = async () => Object.fromEntries(await Promise.all(FILES.map(async (file) =>
    [file, await readFile(join(root, file), "utf8")] as const)));
  return { root, read, done: () => rm(root, { recursive: true, force: true }) };
}

test("sets both program IDs in every file a build or the client reads, and back again", async () => {
  const copy = await tree();
  try {
    const original = await copy.read();
    const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
    assert.equal(code, 0, JSON.stringify(output));
    assert.equal(output.status, "updated");
    const changed = await copy.read();
    for (const file of FILES) {
      assert.ok(!changed[file]!.includes(MINING) && !changed[file]!.includes(GATE), `${file} keeps an old ID`);
    }
    assert.match(changed["programs/solana/src/lib.rs"]!, new RegExp(`declare_id!\\("${NEW_MINING}"\\)`));
    assert.match(changed["programs/token-gate/src/lib.rs"]!, new RegExp(`declare_id!\\("${NEW_GATE}"\\)`));
    assert.match(changed["programs/token-gate/src/lib.rs"]!, new RegExp(`MINING_PROGRAM_ID: Address = address!\\("${NEW_MINING}"\\)`));
    assert.equal(JSON.parse(changed["idl/coremine.json"]!).address, NEW_MINING);
    assert.equal(JSON.parse(changed["idl/token-gate.json"]!).address, NEW_GATE);
    assert.match(changed["Anchor.toml"]!, new RegExp(`solana = "${NEW_MINING}"\\ncoremine_token_gate = "${NEW_GATE}"`));
    assert.match(changed["test-programs/faulty-mine/src/lib.rs"]!, new RegExp(`declare_id!\\("${NEW_MINING}"\\)`));
    const back = await programIds(["--root", copy.root, "--mining", MINING, "--gate", GATE]);
    assert.equal(back.code, 0, JSON.stringify(back.output));
    assert.deepEqual(await copy.read(), original);
  } finally { await copy.done(); }
});

test("the client takes both program IDs from the IDLs", async () => {
  const { TOKEN_GATE, PROGRAM } = await import("../client/native-client.js");
  assert.equal(PROGRAM, JSON.parse(await readFile(join(solana, "idl/coremine.json"), "utf8")).address);
  assert.equal(TOKEN_GATE, JSON.parse(await readFile(join(solana, "idl/token-gate.json"), "utf8")).address);
});

test("refuses without changing anything when a file does not hold the current ID", async () => {
  const copy = await tree();
  try {
    const lib = join(copy.root, "programs/token-gate/src/lib.rs");
    await writeFile(lib, (await readFile(lib, "utf8")).replace(`address!("${MINING}")`, `address!("${NEW_MINING}")`));
    const before = await copy.read();
    const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.status, "refused");
    assert.equal(output.reason, "unexpected_source");
    assert.deepEqual(await copy.read(), before);
  } finally { await copy.done(); }
});

test("refuses arguments that are not two distinct addresses", async () => {
  for (const argv of [[], ["--mining", NEW_MINING], ["--mining", "x", "--gate", NEW_GATE],
    ["--mining", NEW_MINING, "--gate", NEW_MINING], ["--mining", NEW_MINING, "--gate", NEW_GATE, "extra"]]) {
    const { code, output } = await programIds(argv);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.reason, "invalid_arguments");
  }
});

// The program ID command sets the mining and Gate program IDs everywhere a build and the
// client read them (Anchor's `keys sync`, for both programs at once), or changes nothing.
import test from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { address, getAddressEncoder } from "@solana/kit";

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
const GATE_IDLS = ["idl/token-gate.json", "idl/token-gate.ts"];

function gateMiningBytes(text: string, file: string) {
  const idl: { instructions: Array<{ name: string; accounts: Array<{ name: string;
    pda?: { program?: { value: Array<number> } } }> }> } =
    JSON.parse(text.slice(text.indexOf("{")).replace(/;\s*$/, ""));
  const name = file.endsWith(".json") ? "initialize_supply_v2" : "initializeSupplyV2";
  const value = idl.instructions.find((instruction) => instruction.name === name)
    ?.accounts.find((account) => account.name === "currency")?.pda?.program?.value;
  assert.ok(value, `${file} has no mining program in its currency PDA`);
  return value;
}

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
    for (const file of GATE_IDLS)
      assert.deepEqual(gateMiningBytes(changed[file]!, file), Array.from(getAddressEncoder().encode(address(NEW_MINING))));
    assert.match(changed["Anchor.toml"]!, new RegExp(`solana = "${NEW_MINING}"\\ncoremine_token_gate = "${NEW_GATE}"`));
    assert.match(changed["test-programs/faulty-mine/src/lib.rs"]!, new RegExp(`declare_id!\\("${NEW_MINING}"\\)`));
    const back = await programIds(["--root", copy.root, "--mining", MINING, "--gate", GATE]);
    assert.equal(back.code, 0, JSON.stringify(back.output));
    assert.deepEqual(await copy.read(), original);
  } finally { await copy.done(); }
});

test("swaps mining and Gate IDs without replacing either one twice", async () => {
  const copy = await tree();
  try {
    const original = await copy.read();
    const swapped = await programIds(["--root", copy.root, "--mining", GATE, "--gate", MINING]);
    assert.equal(swapped.code, 0, JSON.stringify(swapped.output));
    const changed = await copy.read();
    assert.equal(JSON.parse(changed["idl/coremine.json"]!).address, GATE);
    assert.equal(JSON.parse(changed["idl/token-gate.json"]!).address, MINING);
    assert.match(changed["programs/solana/src/lib.rs"]!, new RegExp(`declare_id!\\("${GATE}"\\)`));
    assert.match(changed["programs/token-gate/src/lib.rs"]!, new RegExp(`declare_id!\\("${MINING}"\\)`));
    assert.match(changed["programs/token-gate/src/lib.rs"]!, new RegExp(`MINING_PROGRAM_ID: Address = address!\\("${GATE}"\\)`));
    assert.ok(changed["idl/coremine.ts"]!.includes(GATE));
    assert.ok(changed["idl/token-gate.ts"]!.includes(MINING));
    assert.match(changed["Anchor.toml"]!, new RegExp(`solana = "${GATE}"\\ncoremine_token_gate = "${MINING}"`));
    for (const file of GATE_IDLS)
      assert.deepEqual(gateMiningBytes(changed[file]!, file), Array.from(getAddressEncoder().encode(address(GATE))));
    const back = await programIds(["--root", copy.root, "--mining", MINING, "--gate", GATE]);
    assert.equal(back.code, 0, JSON.stringify(back.output));
    assert.deepEqual(await copy.read(), original);
  } finally { await copy.done(); }
});

test("refuses without writing when either Gate IDL has stale mining program bytes", async () => {
  for (const file of GATE_IDLS) {
    const copy = await tree();
    try {
      const path = join(copy.root, file);
      const text = await readFile(path, "utf8");
      const bytes = gateMiningBytes(text, file);
      const pattern = new RegExp(`\\[\\s*${bytes.join("\\s*,\\s*")}\\s*\\]`, "g");
      const matches = Array.from(text.matchAll(pattern));
      assert.equal(matches.length, 1, `${file} has an ambiguous mining program array`);
      const corrupted = text.replace(matches[0]![0], matches[0]![0].replace(/\d+/, String((bytes[0]! + 1) % 256)));
      assert.notDeepEqual(gateMiningBytes(corrupted, file), bytes);
      await writeFile(path, corrupted);
      const before = await copy.read();
      const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
      assert.equal(code, 2, JSON.stringify(output));
      assert.equal(output.reason, "unexpected_source");
      assert.deepEqual(await copy.read(), before);
    } finally { await copy.done(); }
  }
});

test("refuses without writing when the currency PDA is in an unexpected instruction", async () => {
  for (const file of GATE_IDLS) {
    const copy = await tree();
    try {
      const path = join(copy.root, file);
      const text = await readFile(path, "utf8");
      const name = file.endsWith(".json") ? "initialize_supply_v2" : "initializeSupplyV2";
      const corrupted = text.replace(`"name": "${name}"`, `"name": "${name}_unexpected"`);
      assert.notEqual(corrupted, text);
      await writeFile(path, corrupted);
      const before = await copy.read();
      const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
      assert.equal(code, 2, JSON.stringify(output));
      assert.equal(output.reason, "unexpected_source");
      assert.deepEqual(await copy.read(), before);
    } finally { await copy.done(); }
  }
});

test("refuses without writing when the mining program bytes are ambiguous", async () => {
  const copy = await tree();
  try {
    const file = "idl/token-gate.json";
    const path = join(copy.root, file);
    const text = await readFile(path, "utf8");
    const bytes = gateMiningBytes(text, file);
    await writeFile(path, text.replace('"metadata": {', `"other": [${bytes.join(",")}],\n  "metadata": {`));
    const before = await copy.read();
    const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.reason, "unexpected_source");
    assert.deepEqual(await copy.read(), before);
  } finally { await copy.done(); }
});

test("does not replace a matching array outside the currency PDA", async () => {
  const copy = await tree();
  try {
    const file = "idl/token-gate.json";
    const path = join(copy.root, file);
    const text = await readFile(path, "utf8");
    const bytes = gateMiningBytes(text, file);
    const pattern = new RegExp(`\\[\\s*${bytes.join("\\s*,\\s*")}\\s*\\]`, "g");
    const matches = Array.from(text.matchAll(pattern));
    assert.equal(matches.length, 1);
    const array = matches[0]![0];
    const changed = text.replace(array, array.replace(/\d+/, (value) => `${value}e0`))
      .replace('"metadata": {', `"other": [${bytes.join(",")}],\n  "metadata": {`);
    assert.deepEqual(gateMiningBytes(changed, file), bytes);
    await writeFile(path, changed);
    const before = await copy.read();
    const { code, output } = await programIds(["--root", copy.root, "--mining", NEW_MINING, "--gate", NEW_GATE]);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.reason, "unexpected_source");
    assert.deepEqual(await copy.read(), before);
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

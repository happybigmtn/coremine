// The published docs (docs/*.md, rendered by the site in ../site) must not drift from the code.
// Every code sample is either a region of a tested file, a command whose file exists, a config
// the worker accepts, or arithmetic that runs; every address matches solana/deployments/.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFile, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));
const root = dirname(solana);
const doc = (name: string) => readFile(join(root, "docs", name), "utf8");
/** The site's pages: every doc the sync script publishes. */
const PUBLISHED = ["walkthrough.md", "tokenomics.md", "quickstart-devnet.md", "game-integration.md", "worker-cli.md",
  "networks.md", "security.md", "solana-production-gaps.md", "reviews/2026-10-21-independent-review.md",
  "releases/v1.0.0-devnet.md", "releases/v1.1.0-devnet.md"];
const fences = (text: string) => [...text.matchAll(/(<!-- sample: (\S+) -->\n)?^( *)```(\w*)\n([\s\S]*?)^\3```/gm)]
  .map((match) => ({ sample: match[2], language: match[4], body: match[5].split("\n").map((line) =>
    line.slice(match[3].length)).join("\n").replace(/\n$/, "") }));

function region(source: string, name: string): string {
  const match = new RegExp(`// #region ${name}\\n([\\s\\S]*?)\\n\\s*// #endregion ${name}`).exec(source);
  assert.ok(match, `no region ${name}`);
  const lines = match[1].split("\n");
  const indent = Math.min(...lines.filter((line) => line.trim()).map((line) => line.length - line.trimStart().length));
  return lines.map((line) => line.slice(indent)).join("\n");
}

test("every marked sample equals its region in a tested file, and no TypeScript or Rust sample is unmarked", async () => {
  let checked = 0;
  for (const name of PUBLISHED) {
    for (const fence of fences(await doc(name))) {
      if (fence.sample) {
        const [file, name_] = fence.sample.split("#");
        assert.equal(fence.body, region(await readFile(join(root, file!), "utf8"), name_!), `${name}: ${fence.sample}`);
        checked += 1;
      } else assert.ok(!["ts", "typescript", "js", "rust"].includes(fence.language), `${name}: unmarked ${fence.language} sample`);
    }
  }
  assert.ok(checked >= 7);
});

test("every address on the networks page is the one in solana/deployments", async () => {
  const page = await doc("networks.md");
  const r3 = JSON.parse(await readFile(join(solana, "deployments/devnet.json"), "utf8"));
  const r2 = JSON.parse(await readFile(join(solana, "deployments/devnet-r2.json"), "utf8"));
  const known = new Set<string>([r3.miningProgram, r3.gate, r3.currency, r3.mint, r3.founder, r3.teamAllocation.recipient,
    "53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p", r2.currency, r2.mint]);
  const listed = [...page.matchAll(/`([1-9A-HJ-NP-Za-km-z]{32,44})`/g)].map((match) => match[1]!);
  for (const value of listed) assert.ok(known.has(value), `networks.md names ${value}, which no deployment file does`);
  for (const value of [r3.miningProgram, r3.gate, r3.currency, r3.mint, r3.teamAllocation.recipient, r2.currency, r2.mint])
    assert.ok(listed.includes(value), `networks.md omits ${value}`);
  // The supply PDA above is derived, not stored: check it.
  const { nativeSupplyAddress, COREMINE_DEVNET } = await import("../client/game-kit.js");
  assert.equal(await nativeSupplyAddress(COREMINE_DEVNET), "53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p");
});

test("the worker CLI reference lists exactly the worker's refusal reasons", async () => {
  const source = await readFile(join(solana, "client/worker.ts"), "utf8");
  const code = new Set([...source.matchAll(/new Refused\("([a-z_]+)",/g)].map((match) => match[1]!));
  const page = await doc("worker-cli.md");
  const table = page.slice(page.indexOf("## Refusals"), page.indexOf("## Status document"));
  const listed = new Set([...table.matchAll(/^\| `([a-z_]+)` \|/gm)].map((match) => match[1]!)
    .filter((name) => name !== "reason")); // the table's header cell
  assert.deepEqual([...listed].sort(), [...code].sort());
});

test("every command in a shell sample names files that exist", async () => {
  for (const name of PUBLISHED) {
    for (const fence of fences(await doc(name)).filter((item) => item.language === "sh")) {
      for (const match of fence.body.matchAll(/node --import tsx (\S+\.ts)/g)) {
        const file = match[1]!.replace(/^solana\//, "");
        assert.ok(existsSync(join(solana, file)), `${name}: ${match[1]} does not exist`);
      }
      for (const match of fence.body.matchAll(/(solana\/tools\/\S+\.sh)/g))
        assert.ok(existsSync(join(root, match[1]!)), `${name}: ${match[1]} does not exist`);
      for (const match of fence.body.matchAll(/make -C (\S+)/g))
        assert.ok(existsSync(join(root, match[1]!, "Makefile")), `${name}: no Makefile in ${match[1]}`);
      for (const match of fence.body.matchAll(/worker\.ts (\w+)/g))
        assert.ok(["start", "resume", "status", "stop", "start|resume|status|stop"].includes(match[1]!) || match[1] === "start", match[1]);
    }
  }
});

test("the quickstart's worker config passes the worker's own validation", async () => {
  const fence = fences(await doc("quickstart-devnet.md")).find((item) => item.language === "json");
  assert.ok(fence);
  const directory = await mkdtemp(join(tmpdir(), "coremine-quickstart-"));
  const config = fence.body.replace("<your recipient address>", "4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT");
  await writeFile(join(directory, "worker.json"), config, { mode: 0o600 });
  const output = await new Promise<Record<string, unknown>>((done, fail) =>
    execFile(process.execPath, ["--import", "tsx", "client/worker.ts", "status", "--config", join(directory, "worker.json")],
      { cwd: solana }, (_error, stdout) => { try { done(JSON.parse(stdout)); } catch (thrown) { fail(thrown); } }));
  // The config is valid; the first refusal is the keypair file this sample leaves to the reader.
  assert.equal(output.status, "refused");
  assert.notEqual(output.reason, "invalid_config", JSON.stringify(output));
  assert.equal(JSON.parse(config).currency, JSON.parse(await readFile(join(solana, "deployments/devnet.json"), "utf8")).currency);
});

test("the walkthrough's arithmetic appendix runs", async () => {
  const fence = fences(await doc("walkthrough.md")).find((item) => item.language === "python");
  assert.ok(fence);
  const run = spawnSync("python3", ["-I", "-c", fence.body], { encoding: "utf8", cwd: resolve(tmpdir()) });
  assert.equal(run.status, 0, run.stderr);
});

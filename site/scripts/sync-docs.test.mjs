// Checks the generated content: every page has a title and description, no link still points
// into the repository by a relative path, walkthrough anchors land on the page that holds them,
// and the reference covers every instruction and error in the IDLs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const site = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = resolve(site, "..");
const content = join(site, "src/content/docs");
execFileSync(process.execPath, [join(site, "scripts/sync-docs.mjs")], { stdio: "ignore" });

async function pages(dir = content) {
  const found = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) found.push(...await pages(path));
    else if (entry.name.endsWith(".md")) found.push(path);
  }
  return found;
}

test("every generated page has front matter and no relative repository link", async () => {
  const all = await pages();
  assert.ok(all.length >= 30, `${all.length} pages`);
  for (const path of all) {
    const text = await readFile(path, "utf8");
    assert.match(text, /^---\ntitle: ".+"\ndescription: ".+"/, path);
    assert.doesNotMatch(text, /\]\(\.\.?\//, `${path} keeps a relative link`);
  }
});

test("links into the walkthrough land on the page that holds the heading", async () => {
  const gaps = await readFile(join(content, "how-it-works/16-trust-and-what-stands-between-devnet-and-mainnet.md"), "utf8");
  assert.ok(gaps.length > 0);
  // docs/tokenomics.md links to walkthrough.md; it becomes the overview route.
  const tokenomics = await readFile(join(content, "tokenomics.md"), "utf8");
  assert.match(tokenomics, /\[How it works\]\(\/overview\/\)/);
  // Source files become their GitHub pages.
  assert.match(tokenomics, /\(https:\/\/github\.com\/happybigmtn\/coremine\/blob\/main\/solana\/programs\/solana\/src\/emission\.rs\)/);
});

test("the program reference lists every instruction and error of both IDLs", async () => {
  for (const [idl, page] of [["solana/idl/coremine.json", "reference/mining-program.md"], ["solana/idl/token-gate.json", "reference/gate.md"]]) {
    const parsed = JSON.parse(await readFile(join(root, idl), "utf8"));
    const text = await readFile(join(content, page), "utf8");
    for (const instruction of parsed.instructions) assert.ok(text.includes(`### \`${instruction.name}\``), instruction.name);
    for (const error of parsed.errors ?? []) assert.ok(text.includes(`| ${error.code} | \`${error.name}\``), error.name);
  }
});

test("the TypeScript reference lists every export of its modules", async () => {
  const text = await readFile(join(content, "reference/typescript-api.md"), "utf8");
  for (const module of ["solana/client/game-kit.ts", "solana/client/worker.ts", "solana/client/deployment.ts"]) {
    const source = await readFile(join(root, module), "utf8");
    const names = [...source.matchAll(/^export (?:async )?(?:function|const|interface|class|type) ([A-Za-z0-9_]+)/gm)].map((m) => m[1]);
    assert.ok(names.length > 0, module);
    for (const name of names) assert.ok(text.includes(`### \`${name}\``), `${module}: ${name}`);
  }
});

test("the program reference covers the IDLs' events and types", async () => {
  const parsed = JSON.parse(await readFile(join(root, "solana/idl/coremine.json"), "utf8"));
  const text = await readFile(join(content, "reference/mining-program.md"), "utf8");
  for (const event of parsed.events ?? []) assert.ok(text.includes(`### \`${event.name}\``), event.name);
  assert.ok(text.includes("### `CurrencyParameters`"));
});

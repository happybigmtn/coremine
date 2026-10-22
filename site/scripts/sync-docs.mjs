// Generates the site's content from the repository, so the site and the repo never drift:
// - pages from docs/*.md (the walkthrough split into one page per part), with repo links
//   rewritten (another published doc becomes its route, anything else its GitHub source);
// - the program reference from the IDLs (solana/idl/*.json), linked to each handler's source;
// - the TypeScript API reference from the exported, documented declarations of the client;
// - the changelog and release notes.
// Only src/content/docs/index.mdx (the landing page) is written by hand. Everything this script
// writes is listed in .gitignore and rebuilt by `npm run build`.
import { mkdir, readFile, readdir, rm, writeFile, copyFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { dirname, join, posix, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import GithubSlugger from "github-slugger";

const site = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = resolve(site, "..");
const out = join(site, "src/content/docs");
const REPOSITORY = "https://github.com/happybigmtn/coremine";
const source = (path) => `${REPOSITORY}/blob/main/${path}`;

/** One published page: where it comes from, its route, and its place in the sidebar. */
const pages = [];
const routes = new Map();          // repo path (docs/x.md) -> route of its first page
const anchors = new Map();         // `${repo path}#${slug}` -> route#slug (walkthrough parts)

// --- the walkthrough, one page per part -----------------------------------------------------
async function splitWalkthrough() {
  const path = "docs/walkthrough.md";
  const lines = (await readFile(join(root, path), "utf8")).split("\n");
  const intro = [];
  const parts = [];
  let current = null;
  for (const line of lines) {
    const part = /^## (?:(\d+)\. )?(.*)$/.exec(line);
    if (part) {
      current = { number: part[1] === undefined ? null : Number(part[1]), heading: part[2], raw: line.slice(3), lines: [] };
      parts.push(current);
    } else if (current) current.lines.push(line);
    else if (!line.startsWith("# ")) intro.push(line);
  }
  const overviewParts = (part) => part.number === 0 || part.number === 1;
  const routeOf = (part) => overviewParts(part) ? "overview"
    : `how-it-works/${part.number === null ? "" : `${String(part.number).padStart(2, "0")}-`}${new GithubSlugger().slug(part.heading)}`;
  // Anchors as GitHub numbers them over the whole file, mapped to the page each heading lands on.
  const whole = new GithubSlugger();
  const perPage = new Map();
  for (const part of parts) {
    const route = routeOf(part);
    if (!perPage.has(route)) perPage.set(route, new GithubSlugger());
    const original = whole.slug(part.raw);
    anchors.set(`${path}#${original}`, overviewParts(part) ? `${route}#${perPage.get(route).slug(part.heading)}` : route);
    for (const line of part.lines) {
      const heading = /^#{3,6} (.*)$/.exec(line);
      if (heading) anchors.set(`${path}#${whole.slug(heading[1])}`, `${route}#${perPage.get(route).slug(heading[1])}`);
    }
  }
  const kept = parts.filter((part) => part.heading !== "Contents");
  const overviewBody = [...intro, ...kept.filter(overviewParts).flatMap((part) => [`## ${part.heading}`, ...part.lines])].join("\n");
  pages.push({ path, route: "overview", title: "Overview", body: overviewBody, order: 1, group: "start",
    description: "What Coremine is, why a coin paid for with time, and a map of the repository." });
  kept.filter((part) => !overviewParts(part)).forEach((part, index) => {
    const body = part.lines.map((line) => line.replace(/^(#{3,6}) /, (hashes) => `${hashes.slice(1)} `)).join("\n");
    pages.push({ path, route: routeOf(part), title: part.heading, body, order: index + 1, group: "how",
      description: firstSentence(body) });
  });
  routes.set(path, "overview");
}
/** Records every heading's slug on a single-file page. */
function registerAnchors(path, route, lines) {
  const slugger = new GithubSlugger();
  for (const line of lines) {
    const heading = /^#{2,6} (.*)$/.exec(line);
    if (heading) { const slug = slugger.slug(heading[1]); anchors.set(`${path}#${slug}`, `${route}#${slug}`); }
  }
}
function firstSentence(body) {
  const paragraph = body.split("\n\n").map((block) => block.trim())
    .find((block) => block && !/^[#|`!<>-]/.test(block) && !/^\d+\./.test(block)) ?? "";
  const plain = paragraph.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/[`*_]/g, "").replace(/\s+/g, " ");
  const sentence = /^(.{20,200}?[.!?])(\s|$)/.exec(plain);
  return (sentence ? sentence[1] : plain.slice(0, 160)).trim();
}

// --- single-file docs -------------------------------------------------------------------------
// [source, route, group, order, sidebar label]
const singles = [
  ["docs/quickstart-devnet.md", "quickstart", "start", 2, "Quickstart: mine on devnet"],
  ["docs/game-integration.md", "game-integration", "start", 3, "Game integration"],
  ["docs/tokenomics.md", "tokenomics", "start", 4, "Tokenomics"],
  ["docs/networks.md", "networks", "start", 5, "Networks"],
  ["docs/worker-cli.md", "reference/worker-cli", "reference", 3, "Worker CLI"],
  ["docs/security.md", "security", "security", 1, "Security and audit status"],
  ["docs/reviews/2026-10-21-independent-review.md", "security/independent-review-2026-10-21", "security", 2,
    "Independent review, 2026-10-21"],
  ["docs/solana-production-gaps.md", "security/production-gaps", "security", 3, "Production gaps"],
  ["docs/releases/v1.1.0-devnet.md", "changelog/v1-1-0-devnet", "changelog", 1, "v1.1.0-devnet"],
  ["docs/releases/v1.0.0-devnet.md", "changelog/v1-0-0-devnet", "changelog", 2, "v1.0.0-devnet"],
  ["CHANGELOG.md", "changelog/history", "changelog", 3, "Development history"],
];
async function addSingles() {
  for (const [path, route, group, order, label] of singles) {
    const text = await readFile(join(root, path), "utf8");
    const title = (/^# (.*)$/m.exec(text)?.[1] ?? route).trim();
    const body = text.replace(/^# .*\n/m, "");
    pages.push({ path, route, title, body, group, order, label, description: firstSentence(body) });
    routes.set(path, route);
    registerAnchors(path, route, body.split("\n"));
  }
}

// --- the program reference, from the IDLs ------------------------------------------------------
function typeName(type) {
  if (typeof type === "string") return type;
  if (type.array) return `[${typeName(type.array[0])}; ${type.array[1]}]`;
  if (type.vec) return `Vec<${typeName(type.vec)}>`;
  if (type.option) return `Option<${typeName(type.option)}>`;
  if (type.defined) return typeof type.defined === "string" ? type.defined : type.defined.name;
  return JSON.stringify(type);
}
const cell = (text) => String(text).replace(/\|/g, "\\|");
async function handlerLocations(directory) {
  const found = new Map();
  async function walk(dir) {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith(".rs")) {
        const lines = (await readFile(path, "utf8")).split("\n");
        lines.forEach((line, index) => {
          const match = /^\s*pub fn ([a-z0-9_]+)\s*\(/.exec(line);
          if (match && !found.has(match[1])) found.set(match[1], `${relative(root, path)}#L${index + 1}`);
        });
      }
    }
  }
  await walk(join(root, directory));
  return found;
}
async function programReference(idlPath, route, title, programDir, order) {
  const idl = JSON.parse(await readFile(join(root, idlPath), "utf8"));
  // Handlers live in instructions/*; the program module's entry points delegate to them.
  const locations = await handlerLocations(programDir);
  const lines = [
    `Generated from [\`${idlPath}\`](${source(idlPath)}) by \`site/scripts/sync-docs.mjs\`. The program`,
    `address on \`main\` is a placeholder, \`${idl.address}\`; the devnet address is on the [Networks](/networks/) page.`,
    "",
    `${idl.instructions.length} instructions, ${(idl.accounts ?? []).length} account types, ${(idl.events ?? []).length} events and ${(idl.errors ?? []).length} errors.`,
    "",
    "## Instructions",
    "",
  ];
  for (const instruction of [...idl.instructions].sort((a, b) => a.name.localeCompare(b.name))) {
    lines.push(`### \`${instruction.name}\``, "");
    if (instruction.docs?.length) lines.push(instruction.docs.join(" "), "");
    const where = locations.get(instruction.name);
    if (where) lines.push(`Handler: [\`${where.replace(/#L\d+$/, "")}\`](${source(where)}).`, "");
    if (instruction.args.length) {
      lines.push("| Argument | Type |", "| --- | --- |");
      for (const arg of instruction.args) lines.push(`| \`${arg.name}\` | \`${cell(typeName(arg.type))}\` |`);
      lines.push("");
    } else lines.push("No arguments.", "");
    lines.push("| Account | Writable | Signer | Notes |", "| --- | --- | --- | --- |");
    for (const account of instruction.accounts) {
      const notes = [account.address ? `fixed: \`${account.address}\`` : "", account.pda ? "PDA" : "",
        account.optional ? "optional" : ""].filter(Boolean).join(", ");
      lines.push(`| \`${account.name}\` | ${account.writable ? "yes" : ""} | ${account.signer ? "yes" : ""} | ${notes} |`);
    }
    lines.push("");
  }
  const types = new Map((idl.types ?? []).map((type) => [type.name, type]));
  lines.push("## Accounts", "");
  for (const account of idl.accounts ?? []) {
    lines.push(`### \`${account.name}\``, "");
    const fields = types.get(account.name)?.type?.fields ?? [];
    if (fields.length) {
      lines.push("| Field | Type |", "| --- | --- |");
      for (const field of fields) lines.push(`| \`${field.name}\` | \`${cell(typeName(field.type))}\` |`);
      lines.push("");
    }
  }
  const accountNames = new Set((idl.accounts ?? []).map((account) => account.name));
  const eventNames = new Set((idl.events ?? []).map((event) => event.name));
  if (idl.events?.length) {
    lines.push("## Events", "");
    for (const event of idl.events) {
      lines.push(`### \`${event.name}\``, "");
      const fields = types.get(event.name)?.type?.fields ?? [];
      if (fields.length) {
        lines.push("| Field | Type |", "| --- | --- |");
        for (const field of fields) lines.push(`| \`${field.name}\` | \`${cell(typeName(field.type))}\` |`);
        lines.push("");
      }
    }
  }
  const others = (idl.types ?? []).filter((type) => !accountNames.has(type.name) && !eventNames.has(type.name));
  if (others.length) {
    lines.push("## Types", "", "Argument and nested types the instructions, accounts and events above refer to.", "");
    for (const type of others) {
      lines.push(`### \`${type.name}\``, "");
      if (type.type.kind === "struct" && type.type.fields?.length) {
        lines.push("| Field | Type |", "| --- | --- |");
        for (const field of type.type.fields) lines.push(`| \`${field.name ?? ""}\` | \`${cell(typeName(field.type ?? field))}\` |`);
      } else if (type.type.kind === "enum") {
        lines.push("| Variant |", "| --- |");
        for (const variant of type.type.variants) lines.push(`| \`${variant.name}\` |`);
      } else lines.push("`" + cell(JSON.stringify(type.type)) + "`");
      lines.push("");
    }
  }
  if (idl.constants?.length) {
    lines.push("## Constants", "", "| Name | Type | Value |", "| --- | --- | --- |");
    for (const constant of idl.constants) lines.push(`| \`${constant.name}\` | \`${typeName(constant.type)}\` | \`${cell(constant.value)}\` |`);
    lines.push("");
  }
  lines.push("## Errors", "", "| Code | Name | Message |", "| --- | --- | --- |");
  for (const error of idl.errors ?? []) lines.push(`| ${error.code} | \`${error.name}\` | ${cell(error.msg ?? "")} |`);
  pages.push({ path: idlPath, route, title, body: lines.join("\n"), group: "reference", order,
    description: `Every instruction, account, constant and error of the ${title.toLowerCase()}, generated from its IDL.`,
    generated: true });
}

// --- the TypeScript API reference --------------------------------------------------------------
async function typescriptReference() {
  const modules = [
    ["solana/client/game-kit.ts", "The game kit: what a game needs to use the coin."],
    ["solana/client/worker.ts", "The worker, as a library: the command runner and its exit codes."],
    ["solana/client/deployment.ts", "Preparing a currency deployment and pinning the created currency."],
  ];
  const lines = ["Generated from the documented exports of the client modules by `site/scripts/sync-docs.mjs`.",
    "Each entry is the declaration and its doc comment as written in the source.", ""];
  for (const [path, summary] of modules) {
    const text = await readFile(join(root, path), "utf8");
    lines.push(`## \`${posix.basename(path)}\``, "", `${summary} Source: [\`${path}\`](${source(path)}).`, "");
    // Every export, with the doc comment directly above it when there is one.
    const pattern = /(?:\/\*\*((?:(?!\*\/)[\s\S])*)\*\/\s*\n)?^(export (?:async )?(?:function|const|interface|class|type) ([A-Za-z0-9_]+)[^\n]*)/gm;
    for (const match of text.matchAll(pattern)) {
      const doc = (match[1] ?? "").split("\n").map((line) => line.replace(/^\s*\* ?/, "")).join(" ").replace(/\s+/g, " ").trim();
      const signature = match[2].replace(/\s*\{\s*$/, "").replace(/\s*=\s*$/, "").trim();
      lines.push(`### \`${match[3]}\``, "", "```ts", signature, "```", "", doc || "No doc comment in the source.", "");
    }
  }
  pages.push({ path: "solana/client/game-kit.ts", route: "reference/typescript-api", title: "TypeScript API", body: lines.join("\n"),
    group: "reference", order: 4, description: "The game kit, the worker and deployment helpers, from their source.", generated: true });
}

// --- links and output ---------------------------------------------------------------------------
function rewriteLinks(page) {
  const from = posix.dirname(page.path);
  return page.body.replace(/(!?)\[([^\]]*)\]\(([^)\s]+)\)/g, (whole, bang, label, target) => {
    if (/^[a-z]+:/.test(target) || target.startsWith("/")) return whole;
    const [file, anchor] = target.split("#");
    const resolved = file ? posix.normalize(posix.join(from, file)) : page.path;
    if (bang && resolved.startsWith("docs/diagrams/")) return `![${label}](/diagrams/${posix.basename(resolved)})`;
    const keyed = anchor ? anchors.get(`${resolved}#${anchor}`) : undefined;
    if (keyed) return `[${label}](/${keyed.includes("#") ? keyed.replace("#", "/#") : `${keyed}/`})`;
    if (routes.has(resolved)) return `[${label}](/${routes.get(resolved)}/${anchor ? `#${anchor}` : ""})`;
    if (!existsSync(join(root, resolved))) throw new Error(`${page.path}: link to missing ${target}`);
    return `[${label}](${source(resolved)}${anchor ? `#${anchor}` : ""})`;
  });
}
const yaml = (text) => JSON.stringify(text);
async function main() {
  // Everything here but the hand-written landing page is generated.
  await mkdir(out, { recursive: true });
  for (const entry of await readdir(out)) if (entry !== "index.mdx") await rm(join(out, entry), { recursive: true, force: true });
  await splitWalkthrough();
  await addSingles();
  await programReference("solana/idl/coremine.json", "reference/mining-program", "Mining program", "solana/programs/solana/src", 1);
  await programReference("solana/idl/token-gate.json", "reference/gate", "Gate program", "solana/programs/token-gate/src", 2);
  await typescriptReference();
  const groups = { start: "Start here", how: "How it works", reference: "Reference", security: "Security", changelog: "Changelog" };
  for (const page of pages) {
    const target = join(out, `${page.route}.md`);
    await mkdir(dirname(target), { recursive: true });
    const editUrl = page.generated ? false : `${REPOSITORY}/edit/main/${page.path}`;
    const front = ["---", `title: ${yaml(page.title)}`, `description: ${yaml(page.description || page.title)}`,
      `sidebar:`, `  order: ${page.order}`, ...(page.label ? [`  label: ${yaml(page.label)}`] : []), `editUrl: ${editUrl === false ? "false" : yaml(editUrl)}`,
      `# Generated by site/scripts/sync-docs.mjs from ${page.path} (group: ${groups[page.group]}). Edit the source, not this file.`,
      "---", ""].join("\n");
    await writeFile(target, front + rewriteLinks(page).trim() + "\n");
  }
  await rm(join(site, "public/diagrams"), { recursive: true, force: true });
  await mkdir(join(site, "public/diagrams"), { recursive: true });
  for (const file of await readdir(join(root, "docs/diagrams")))
    await copyFile(join(root, "docs/diagrams", file), join(site, "public/diagrams", file));
  console.log(`synced ${pages.length} pages`);
}
await main();

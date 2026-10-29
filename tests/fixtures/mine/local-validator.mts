// CM-09's local chain for the Mine view journey: a private solana-test-validator with the
// pinned Coremine programs at their devnet IDs, a currency deployed by a generated founder
// with short windows, and the files a player would hand the terminal's Mine view: a worker
// config (recipient = the player's wallet), its deployment manifest, the payer's keypair and a
// mine profile. Modelled on the pinned tag's `solana/tools/local-validator-smoke.ts`, which
// runs the worker itself; here the terminal does.
//
// Run with the pinned checkout's own node modules:
//   node --import tsx tests/fixtures/mine/local-validator.mts --checkout DIR --programs DIR --work-dir DIR
// (cwd = DIR/solana, so tsx resolves from the checkout). It prints one JSON line once the
// currency is final, then holds the validator until stdin closes or SIGTERM, and tears it down.
//
// Everything is local: the validator binds 127.0.0.1 and every key is generated for the run.
import { parseArgs } from "node:util";
import { spawn, type ChildProcess } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { createWriteStream } from "node:fs";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const { values } = parseArgs({ options: { checkout: { type: "string" }, programs: { type: "string" },
  "work-dir": { type: "string" }, validator: { type: "string", default: "solana-test-validator" } } });
if (!values.checkout || !values.programs || !values["work-dir"])
  throw new Error("usage: local-validator.mts --checkout DIR --programs DIR --work-dir DIR [--validator BIN]");
const checkout = resolve(values.checkout);
const solana = join(checkout, "solana");
const work = resolve(values["work-dir"]);
const fromCheckout = createRequire(join(solana, "package.json"));
const load = (path: string) => import(pathToFileURL(join(solana, path)).href);
const kit = await import(pathToFileURL(fromCheckout.resolve("@solana/kit")).href);
const { prepareNativeDeployment } = await load("client/deployment.ts");
const { PROGRAM, TOKEN_GATE } = await load("client/native-client.ts");
const { recordedPin, sendPreparedCurrency, upgradeablePin } = await load("client/network-deployment.ts");
const exampleProfile = JSON.parse(await readFile(join(solana, "configs/example-local-profile.json"), "utf8"));

const SYSTEM = kit.address("11111111111111111111111111111111");
const TOKEN = kit.address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const ASSOCIATED = kit.address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function freePorts(): Promise<number> {
  const free = (port: number) => new Promise<boolean>((done) => {
    const server = createServer();
    server.once("error", () => done(false));
    server.listen(port, "127.0.0.1", () => server.close(() => done(true)));
  });
  for (let attempt = 0; attempt < 50; attempt++) {
    const base = 20_000 + Math.floor(Math.random() * 400) * 100;
    let ok = true;
    for (let port = base; port < base + 40 && ok; port++) ok = await free(port);
    if (ok) return base;
  }
  throw new Error("no free block of 40 local ports");
}

async function newKeypair(path: string) {
  const jwk = generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" });
  const bytes = [...Buffer.from(jwk.d!, "base64url"), ...Buffer.from(jwk.x!, "base64url")];
  await writeFile(path, JSON.stringify(bytes), { mode: 0o600 });
  return kit.createKeyPairSignerFromBytes(Uint8Array.from(bytes));
}

/** A public key only: the player's wallet, whose secret this fixture never keeps. */
function walletAddress(): Promise<string> {
  const jwk = generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" });
  return kit.getAddressDecoder().decode(Buffer.from(jwk.x!, "base64url"));
}

await mkdir(work, { recursive: true, mode: 0o700 });
const worker = join(work, "worker");
await mkdir(worker, { mode: 0o700 });
const payer = await newKeypair(join(worker, "id.json"));
const wallet = await walletAddress();
const mining = join(resolve(values.programs), "solana.so");
const gate = join(resolve(values.programs), "coremine_token_gate.so");

const base = await freePorts();
const output = createWriteStream(join(work, "validator.out"));
const child: ChildProcess = spawn(values.validator!, ["--ledger", join(work, "ledger"), "--reset", "--quiet",
  "--bind-address", "127.0.0.1", "--rpc-port", String(base), "--faucet-port", String(base + 2),
  "--gossip-port", String(base + 3), "--dynamic-port-range", `${base + 4}-${base + 39}`,
  "--mint", payer.address, "--ticks-per-slot", "16",
  "--upgradeable-program", PROGRAM, mining, "none",
  "--upgradeable-program", TOKEN_GATE, gate, "none"], { stdio: ["ignore", "pipe", "pipe"] });
child.stdout!.pipe(output);
child.stderr!.pipe(output);
let exited = false;
const done = new Promise<void>((resolve) => child.on("exit", () => { exited = true; resolve(); }));
const teardown = async () => {
  if (!exited) {
    child.kill("SIGTERM");
    await Promise.race([done, sleep(20_000)]);
    if (!exited) { child.kill("SIGKILL"); await done; }
  }
  await rm(join(work, "ledger"), { recursive: true, force: true });
};
process.on("SIGTERM", () => { void teardown().then(() => process.exit(0)); });

try {
  const rpcUrl = `http://127.0.0.1:${base}`;
  const rpc = kit.createSolanaRpc(rpcUrl);
  for (let attempt = 0; ; attempt++) {
    if (exited) throw new Error(`the validator exited during startup; see ${join(work, "validator.out")}`);
    const finalized = await rpc.getSlot({ commitment: "finalized" }).send().catch(() => 0n);
    if (finalized > 0n) break;
    if (attempt > 240) throw new Error("the validator did not finalize a slot within two minutes");
    await sleep(500);
  }
  const genesis = await rpc.getGenesisHash().send();
  const programs = {
    mining: await upgradeablePin({ program: PROGRAM, code: new Uint8Array(await readFile(mining)), slot: 0n,
      upgradeAuthority: SYSTEM }),
    gate: await upgradeablePin({ program: TOKEN_GATE, code: new Uint8Array(await readFile(gate)), slot: 0n,
      upgradeAuthority: SYSTEM }),
    token: await recordedPin(rpc, TOKEN), associated: await recordedPin(rpc, ASSOCIATED) };
  const prepared = await prepareNativeDeployment({ ...exampleProfile, label: "EDGE CM-09 Mine view journey",
    founder: payer.address, tokenProgram: TOKEN, genesis, workWindow: "60", proofWindow: "900",
    windowBudget: { sequentialWorkSeconds: "5", seedFinalitySeconds: "10", commitInclusionSeconds: "10",
      boundaryFinalitySeconds: "10", proofGenerationSeconds: "10", finalizedStepSeconds: "8", retrySeconds: "30",
      admissionInclusionSeconds: "10" } });
  await sendPreparedCurrency(rpc, prepared.instruction, payer);
  const json = (value: unknown) => JSON.stringify(value, (_, item: unknown) =>
    typeof item === "bigint" ? item.toString() : item, 2);
  await writeFile(join(worker, "deployment.json"), json({ ...prepared.admission, programs }), { mode: 0o600 });
  await writeFile(join(worker, "worker.json"), json({ version: 1,
    rpcUrls: [rpcUrl, rpcUrl.replace("127.0.0.1", "localhost")],
    keypairPath: "id.json", currency: prepared.currency, recipient: wallet, deploymentManifest: "deployment.json",
    budget: { maximumFeeLamports: "100000", maximumRentLamports: "100000000", reserveLamports: "1000000",
      maximumPriorityMicroLamports: "0" },
    minerExecutable: join(checkout, "perp_miner/build/perp-miner"), stateRoot: "state", pollIntervalMs: "500" }),
  { mode: 0o600 });
  const profile = join(work, "mine.json");
  await writeFile(profile, json({ version: 1, checkout, config: "worker/worker.json", wallet, symbol: "CMLOC" }),
    { mode: 0o600 });
  process.stdout.write(`${JSON.stringify({ ready: true, profile, rpcUrl, wallet, payer: payer.address,
    currency: prepared.currency, mint: prepared.mint, genesis })}\n`);
  process.stdin.resume();
  await new Promise<void>((resolve) => { process.stdin.on("end", resolve); process.stdin.on("close", resolve); });
} catch (thrown) {
  process.stdout.write(`${JSON.stringify({ ready: false, detail: String(thrown).slice(0, 500) })}\n`);
  process.exitCode = 1;
} finally {
  await teardown();
}

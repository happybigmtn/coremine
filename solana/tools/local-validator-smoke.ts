// Smoke test of the mining worker on a real local solana-test-validator: real slots,
// SlotHashes, Clock and finality, not the simulator's controlled clock. One command
// starts a private validator with the built mining and Gate programs, has a founder
// deploy a currency from the offline v3 deployment preparer, runs the actual worker
// command until it has collected the requested epochs, reconciles the result against
// finalized chain state and tears the validator down. It prints one JSON document.
//
// Everything is local: the validator binds 127.0.0.1 only and every key is generated
// for the run. Nothing is signed for or sent to any other network.
import { parseArgs } from "node:util";
import { spawn, type ChildProcess } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import { createWriteStream } from "node:fs";
import { access, constants, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { homedir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  address,
  appendTransactionMessageInstructions,
  createKeyPairSignerFromBytes,
  createSolanaRpc,
  createTransactionMessage,
  getAddressDecoder,
  getAddressEncoder,
  getBase64EncodedWireTransaction,
  getProgramDerivedAddress,
  getSignatureFromTransaction,
  getU64Encoder,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type Signature,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import { fetchMint, fetchToken } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import exampleProfile from "../configs/example-local-profile.json" with { type: "json" };
import { prepareNativeDeployment } from "../client/deployment.js";
import { PROGRAM, TOKEN_GATE, type NativeDeploymentAdmissionV1, type NativeExecutablePinV1 } from "../client/native-client.js";

const SOLANA = dirname(dirname(fileURLToPath(import.meta.url)));
const UPGRADEABLE_LOADER = address("BPFLoaderUpgradeab1e11111111111111111111111");
const SYSTEM = address("11111111111111111111111111111111");
const TOKEN = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const USAGE = "usage: local-validator-smoke.ts [--epochs N] [--ticks-per-slot N] [--work-dir DIR] [--keep-ledger]";

/** A missing prerequisite: nothing was started. */
class Refused extends Error {
  constructor(readonly reason: string, detail: string) { super(detail); }
}
const log = (event: Record<string, unknown>) => process.stderr.write(`${JSON.stringify({ smoke: event })}\n`);
const sleep = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
const json = (value: unknown) => JSON.stringify(value, (_, item: unknown) =>
  typeof item === "bigint" ? item.toString() : item);

function options(argv: ReadonlyArray<string>) {
  let parsed;
  try {
    parsed = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
      epochs: { type: "string", default: "1" }, "ticks-per-slot": { type: "string", default: "16" },
      "work-dir": { type: "string" }, "keep-ledger": { type: "boolean", default: false } } });
  } catch { throw new Refused("invalid_arguments", USAGE); }
  const count = (text: string, max: number) => {
    if (!/^[1-9][0-9]*$/.test(text) || Number(text) > max) throw new Refused("invalid_arguments", USAGE);
    return Number(text);
  };
  return { epochs: count(parsed.values.epochs, 100), ticksPerSlot: count(parsed.values["ticks-per-slot"], 64),
    workDirectory: resolve(parsed.values["work-dir"]
      ?? join(SOLANA, "target", "local-validator-smoke", new Date().toISOString().replace(/[:.]/g, "-"))),
    keepLedger: parsed.values["keep-ledger"] };
}

/** solana-test-validator from PATH, or from the default Agave install. */
async function findValidator(): Promise<string> {
  const candidates = [...(process.env.PATH ?? "").split(delimiter).filter(Boolean),
    join(homedir(), ".local/share/solana/install/active_release/bin")].map((item) => join(item, "solana-test-validator"));
  for (const candidate of candidates)
    if (await access(candidate, constants.X_OK).then(() => true, () => false)) return candidate;
  throw new Refused("validator_unavailable", "solana-test-validator is not on PATH or in ~/.local/share/solana/install");
}

async function requireFile(path: string, reason: string, detail: string, mode = constants.R_OK) {
  if (!await access(path, mode).then(() => true, () => false)) throw new Refused(reason, `${detail}: ${path}`);
  return path;
}

/** A block of local TCP ports nothing listens on: RPC, its PubSub (RPC + 1), faucet, gossip,
 * then the validator's dynamic range. */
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
  throw new Refused("ports_unavailable", "no free block of 40 local ports");
}

/** A fresh Solana CLI keypair file (64-byte JSON array), private to this user. */
async function newKeypair(path: string) {
  const jwk = generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" });
  const bytes = [...Buffer.from(jwk.d!, "base64url"), ...Buffer.from(jwk.x!, "base64url")];
  await writeFile(path, JSON.stringify(bytes), { mode: 0o600 });
  return createKeyPairSignerFromBytes(Uint8Array.from(bytes));
}

/** Loader-v3 accounts of a program installed at genesis from `code` with the validator's
 * `none` upgrade authority, which it stores as the system program address. Built from the
 * local artifact, not read from the RPC being admitted. */
async function genesisUpgradeablePin(program: Address, code: Uint8Array): Promise<NativeExecutablePinV1> {
  const [programData] = await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER,
    seeds: [getAddressEncoder().encode(program)] });
  const account = new Uint8Array(36);
  account[0] = 2;
  account.set(getAddressEncoder().encode(programData), 4);
  const data = new Uint8Array(45 + code.length);
  data[0] = 3; // ProgramData, installed at slot 0
  data[12] = 1; // Some(upgrade authority) = the system program address (all zero bytes)
  data.set(code, 45);
  return { owner: UPGRADEABLE_LOADER, accountSha256: sha256(account), codeSha256: sha256(code),
    programData: { address: programData, accountSha256: sha256(data), upgradeAuthority: SYSTEM } };
}

type Rpc = ReturnType<typeof createSolanaRpc>;
async function accountBytes(rpc: Rpc, key: Address) {
  const { value } = await rpc.getAccountInfo(key, { encoding: "base64", commitment: "finalized" }).send();
  if (!value) throw new Error(`account ${key} is missing`);
  return { owner: value.owner, bytes: new Uint8Array(Buffer.from(value.data[0], "base64")) };
}

/** The token and associated-token programs the validator release ships, recorded from the
 * validator this run launched before anything else was sent to it. */
async function bundledPin(rpc: Rpc, program: Address): Promise<NativeExecutablePinV1> {
  const account = await accountBytes(rpc, program);
  if (account.owner !== UPGRADEABLE_LOADER)
    return { owner: account.owner, accountSha256: sha256(account.bytes), codeSha256: sha256(account.bytes) };
  const programData = getAddressDecoder().decode(account.bytes.slice(4, 36));
  const data = (await accountBytes(rpc, programData)).bytes;
  return { owner: account.owner, accountSha256: sha256(account.bytes), codeSha256: sha256(data.slice(45)),
    programData: { address: programData, accountSha256: sha256(data),
      upgradeAuthority: data[12] === 0 ? null : getAddressDecoder().decode(data.slice(13, 45)) } };
}
async function waitFinalized(rpc: Rpc, signature: Signature) {
  for (let attempt = 0; attempt < 600; attempt++) {
    const [status] = (await rpc.getSignatureStatuses([signature]).send()).value;
    if (status?.err) throw new Error(`transaction ${signature} failed: ${json(status.err)}`);
    if (status?.confirmationStatus === "finalized") return;
    await sleep(200);
  }
  throw new Error(`transaction ${signature} was not finalized`);
}

interface Validator { rpcUrl: string; stop: () => Promise<void> }
async function startValidator(binary: string, directory: string, mint: Address, ticksPerSlot: number,
  programs: { mining: string; gate: string }): Promise<Validator> {
  const base = await freePorts();
  const ledger = join(directory, "ledger");
  const output = createWriteStream(join(directory, "validator.out"));
  const child: ChildProcess = spawn(binary, ["--ledger", ledger, "--reset", "--quiet",
    "--bind-address", "127.0.0.1", "--rpc-port", String(base), "--faucet-port", String(base + 2),
    "--gossip-port", String(base + 3), "--dynamic-port-range", `${base + 4}-${base + 39}`,
    "--mint", mint, "--ticks-per-slot", String(ticksPerSlot),
    "--upgradeable-program", PROGRAM, programs.mining, "none",
    "--upgradeable-program", TOKEN_GATE, programs.gate, "none"], { stdio: ["ignore", "pipe", "pipe"] });
  child.stdout!.pipe(output);
  child.stderr!.pipe(output);
  let exited = false;
  const done = new Promise<void>((resolve) => child.on("exit", () => { exited = true; resolve(); }));
  const stop = async () => {
    if (exited) return;
    child.kill("SIGTERM");
    await Promise.race([done, sleep(20_000)]);
    if (!exited) { child.kill("SIGKILL"); await done; }
  };
  const rpcUrl = `http://127.0.0.1:${base}`;
  const rpc = createSolanaRpc(rpcUrl);
  for (let attempt = 0; ; attempt++) {
    if (exited) throw new Error(`the validator exited during startup; see ${join(directory, "validator.out")}`);
    const finalized = await rpc.getSlot({ commitment: "finalized" }).send().catch(() => 0n);
    if (finalized > 0n) return { rpcUrl, stop };
    if (attempt > 240) { await stop(); throw new Error("the validator did not finalize a slot within two minutes"); }
    await sleep(500);
  }
}

type WorkerAction = "start" | "resume" | "status";
/** Runs the actual worker command; its progress goes to worker.log, its one JSON document is returned. */
function runWorker(config: string, action: WorkerAction, logPath: string, running?: (child: ChildProcess) => void) {
  const child = spawn(process.execPath, ["--import", "tsx", join(SOLANA, "client", "worker.ts"), action, "--config", config],
    { cwd: SOLANA, stdio: ["ignore", "pipe", "pipe"] });
  running?.(child);
  const progress = createWriteStream(logPath, { flags: "a" });
  child.stderr.pipe(progress);
  let stdout = "";
  child.stdout.on("data", (chunk: Buffer) => { stdout += chunk.toString("utf8"); });
  return new Promise<{ code: number | null; output: Record<string, unknown> }>((done, fail) => child.on("close", (code) => {
    progress.end();
    try { done({ code, output: JSON.parse(stdout) as Record<string, unknown> }); }
    catch { fail(new Error(`worker ${action} did not print one JSON document: ${stdout.slice(0, 300)}`)); }
  }));
}

/** Every transaction the payer signed after `afterSlot`, from the validator's own history.
 * The validator purges its oldest slots (it keeps 800000 shreds, about 20 minutes at 16
 * ticks per slot), so `collect` runs repeatedly while the worker mines and once after. */
function payerHistory(rpc: Rpc, payer: Address, afterSlot: bigint) {
  const seen = new Map<Signature, { feeLamports: bigint; succeeded: boolean }>();
  let running: Promise<void> | undefined;
  const read = async () => {
    const found: Array<Signature> = [];
    let before: Signature | undefined;
    for (;;) {
      const page = await rpc.getSignaturesForAddress(payer, { commitment: "finalized", limit: 1000,
        ...(before ? { before } : {}) }).send();
      const fresh = page.filter((item) => item.slot > afterSlot && !seen.has(item.signature));
      found.push(...fresh.map((item) => item.signature));
      if (page.length < 1000 || fresh.length < page.length) break;
      before = page.at(-1)!.signature;
    }
    for (const signature of found) {
      const transaction = await rpc.getTransaction(signature, { commitment: "finalized", encoding: "json",
        maxSupportedTransactionVersion: 0 }).send();
      if (!transaction?.meta) throw new Error(`transaction ${signature} has no finalized metadata`);
      seen.set(signature, { feeLamports: transaction.meta.fee, succeeded: transaction.meta.err === null });
    }
  };
  return {
    /** Reads the payer's new finalized transactions; concurrent calls share one read. */
    collect: () => (running ??= read().finally(() => { running = undefined; })),
    totals: () => {
      const items = [...seen.values()];
      return { feeLamports: items.reduce((total, item) => total + item.feeLamports, 0n),
        succeeded: items.filter((item) => item.succeeded).length,
        failed: items.filter((item) => !item.succeeded).length };
    },
  };
}

async function smoke(argv: ReadonlyArray<string>) {
  const settings = options(argv);
  const binary = await findValidator();
  const mining = await requireFile(join(SOLANA, "target/deploy/solana.so"), "program_unavailable",
    "build the mining program first (cargo build-sbf, see docs/native-solana-client.md)");
  const gate = await requireFile(join(SOLANA, "target/deploy/coremine_token_gate.so"), "program_unavailable",
    "build the Gate program first (cargo build-sbf, see docs/native-solana-client.md)");
  const miner = await requireFile(resolve(SOLANA, "../perp_miner/build/perp-miner"), "miner_unavailable",
    "build the native miner first (make -C perp_miner)", constants.X_OK);
  const directory = settings.workDirectory;
  await mkdir(directory, { recursive: true, mode: 0o700 });
  const worker = join(directory, "worker");
  await mkdir(worker, { mode: 0o700 });
  // The payer is the validator's mint account (funded at genesis) and also the founder.
  const payer = await newKeypair(join(worker, "id.json"));
  const recipient = (await newKeypair(join(directory, "recipient.json"))).address;
  log({ step: "validator", workDirectory: directory, ticksPerSlot: settings.ticksPerSlot });
  const validator = await startValidator(binary, directory, payer.address, settings.ticksPerSlot, { mining, gate });
  const started = Date.now();
  let workerChild: ChildProcess | undefined;
  const interrupt = () => { workerChild?.kill("SIGTERM"); };
  process.on("SIGINT", interrupt); process.on("SIGTERM", interrupt);
  try {
    const rpc = createSolanaRpc(validator.rpcUrl);
    const genesis = await rpc.getGenesisHash().send();
    const programs: NativeDeploymentAdmissionV1["programs"] = {
      mining: await genesisUpgradeablePin(PROGRAM, new Uint8Array(await readFile(mining))),
      gate: await genesisUpgradeablePin(TOKEN_GATE, new Uint8Array(await readFile(gate))),
      token: await bundledPin(rpc, TOKEN), associated: await bundledPin(rpc, ASSOCIATED) };

    // Short windows and a small T (squarings) sized for a fast local validator. The
    // declared budgets still have to fit the windows, as the preparer requires.
    const prepared = await prepareNativeDeployment({ ...exampleProfile, label: "Local validator smoke test",
      founder: payer.address, tokenProgram: TOKEN, genesis, workWindow: "60", proofWindow: "900",
      windowBudget: { sequentialWorkSeconds: "5", seedFinalitySeconds: "10", commitInclusionSeconds: "10",
        boundaryFinalitySeconds: "10", proofGenerationSeconds: "10", finalizedStepSeconds: "8", retrySeconds: "30",
        admissionInclusionSeconds: "10" } });
    await writeFile(join(directory, "deployment-artifact.json"), JSON.stringify(prepared, null, 2), { mode: 0o600 });
    log({ step: "deploy", currency: prepared.currency, genesis });
    const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
    const deployment = await signTransactionMessageWithSigners(appendTransactionMessageInstructions([{
      programAddress: prepared.instruction.programAddress, accounts: prepared.instruction.accounts,
      data: new Uint8Array(Buffer.from(prepared.instruction.dataBase64, "base64")) }],
    setTransactionMessageLifetimeUsingBlockhash(lifetime, setTransactionMessageFeePayerSigner(payer,
      createTransactionMessage({ version: 0 })))));
    await rpc.sendTransaction(getBase64EncodedWireTransaction(deployment), { encoding: "base64" }).send();
    await waitFinalized(rpc, getSignatureFromTransaction(deployment));

    await writeFile(join(worker, "deployment.json"), JSON.stringify({ ...prepared.admission, programs }, null, 2),
      { mode: 0o600 });
    // Two distinct URLs for the one local validator: the worker requires two endpoints.
    const config = join(worker, "worker.json");
    await writeFile(config, JSON.stringify({ version: 1,
      rpcUrls: [validator.rpcUrl, validator.rpcUrl.replace("127.0.0.1", "localhost")],
      keypairPath: "id.json", currency: prepared.currency, recipient, deploymentManifest: "deployment.json",
      budget: { maximumFeeLamports: "100000", maximumRentLamports: "100000000", reserveLamports: "1000000",
        maximumPriorityMicroLamports: "0" },
      minerExecutable: miner, stateRoot: "state", pollIntervalMs: "500", epochLimit: String(settings.epochs) }, null, 2),
    { mode: 0o600 });

    // Baseline: the payer's finalized balance once the deployment is final.
    const baseline = await rpc.getBalance(payer.address, { commitment: "finalized" }).send();
    const history = payerHistory(rpc, payer.address, baseline.context.slot);
    log({ step: "worker", epochs: settings.epochs, log: join(directory, "worker.log") });
    const collector = setInterval(() => {
      history.collect().catch((thrown: unknown) => log({ historyRetry: String(thrown).slice(0, 200) }));
    }, 20_000);
    let mined;
    try { mined = await runWorker(config, "start", join(directory, "worker.log"), (child) => { workerChild = child; }); }
    finally { clearInterval(collector); workerChild = undefined; }
    if (mined.code !== 0 || mined.output.reason !== "epoch_limit_reached")
      return { exitCode: 1, output: { status: "failed", reason: "worker_did_not_finish", worker: mined.output,
        workDirectory: directory } };
    const report = await runWorker(config, "status", join(directory, "worker.log"));
    if (report.code !== 0) return { exitCode: 1, output: { status: "failed", reason: "worker_status_failed",
      worker: report.output, workDirectory: directory } };

    // Reconcile against finalized chain state.
    log({ step: "reconcile" });
    const status = report.output as { epochs: Array<{ epoch: Address; epochNumber: string; outcome: string }>;
      totals: { epochsCollected: number; transactions: number; failedTransactions: number; feeLamports: string;
        rewardTokens: string };
      budget?: { balanceLamports: string } };
    const program = new Program<Solana>(idl as Solana, { rpc });
    const finalized = { commitment: "finalized" as const };
    const currency = (await program.account.nativeCurrency.fetch(prepared.currency, finalized)).data;
    let rewards = 0n;
    const epochs = [];
    for (const item of status.epochs) {
      const epoch = (await program.account.nativeEpoch.fetch(item.epoch, finalized)).data;
      epochs.push({ ...item, count: epoch.count, collectedCount: epoch.collectedCount, budget: epoch.budget });
      if (item.outcome === "collected") rewards += epoch.budget / epoch.count;
    }
    const destination = (await getProgramDerivedAddress({ programAddress: ASSOCIATED, seeds: [
      getAddressEncoder().encode(recipient), getAddressEncoder().encode(TOKEN),
      getAddressEncoder().encode(prepared.mint)] }))[0];
    const tokens = (await fetchToken(rpc, destination, finalized)).data;
    const supply = (await fetchMint(rpc, prepared.mint, finalized)).data.supply;
    // Rent the payer still holds in accounts: every epoch account it started and the
    // recipient's token account. Every commitment, proof and claim account was closed.
    let rentHeld: bigint = (await rpc.getBalance(destination, finalized).send()).value;
    for (let number = 1n; number <= currency.latestEpoch; number++) {
      const [epoch] = await getProgramDerivedAddress({ programAddress: PROGRAM, seeds: [
        new TextEncoder().encode("native-epoch"), getAddressEncoder().encode(prepared.currency),
        getU64Encoder().encode(number)] });
      rentHeld += (await rpc.getBalance(epoch, finalized).send()).value;
    }
    const balance = (await rpc.getBalance(payer.address, finalized).send()).value;
    await history.collect();
    const transactions = history.totals();
    const checks = {
      epochsCollected: status.totals.epochsCollected === settings.epochs
        && epochs.every((item) => item.outcome === "collected" && item.collectedCount === item.count && item.count >= 1n),
      rewardsMatchStatus: rewards.toString() === status.totals.rewardTokens,
      recipientHoldsRewards: tokens.amount === rewards && tokens.owner === recipient,
      mintSupplyIsMinedTotal: supply === currency.minedTotal && supply === rewards,
      feesMatchChain: transactions.feeLamports.toString() === status.totals.feeLamports,
      // A transaction that landed and failed (for example just after an epoch boundary) is retried
      // by the worker; its journals count it apart, and its fee is in feesMatchChain.
      transactionsMatchChain: transactions.succeeded === status.totals.transactions
        && transactions.failed === status.totals.failedTransactions,
      payerDebitIsFeesPlusRent: baseline.value - balance === transactions.feeLamports + rentHeld,
      statusBalanceMatchesChain: status.budget?.balanceLamports === balance.toString(),
    };
    const passed = Object.values(checks).every(Boolean);
    return { exitCode: passed ? 0 : 1, output: { status: passed ? "passed" : "failed",
      ...(passed ? {} : { reason: "reconciliation_failed" }), checks,
      seconds: Math.round((Date.now() - started) / 1000), workDirectory: directory,
      validator: { rpcUrl: validator.rpcUrl, genesis, ticksPerSlot: settings.ticksPerSlot },
      currency: prepared.currency, mint: prepared.mint, payer: payer.address, recipient,
      windows: { workSeconds: currency.workWindow, proofSeconds: currency.proofWindow, squarings: currency.squarings },
      epochs, startedEpochs: currency.latestEpoch, totals: status.totals,
      chain: { feeLamports: transactions.feeLamports, transactions: transactions.succeeded, failedTransactions: transactions.failed,
        rewardTokens: rewards, recipientTokens: tokens.amount, mintSupply: supply, minedTotal: currency.minedTotal,
        payerDebitLamports: baseline.value - balance, rentHeldLamports: rentHeld } } };
  } finally {
    process.off("SIGINT", interrupt); process.off("SIGTERM", interrupt);
    await validator.stop();
    if (!settings.keepLedger) await rm(join(directory, "ledger"), { recursive: true, force: true });
    log({ step: "teardown", ledgerKept: settings.keepLedger });
  }
}

let result: { exitCode: number; output: Record<string, unknown> };
try { result = await smoke(process.argv.slice(2)); }
catch (thrown) {
  result = thrown instanceof Refused
    ? { exitCode: 2, output: { status: "refused", reason: thrown.reason, detail: thrown.message } }
    : { exitCode: 1, output: { status: "failed", reason: "smoke_failed",
      detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) } };
}
process.stdout.write(`${json({ version: 1, smoke: "solana-local-validator", ...result.output })}\n`);
process.exitCode = result.exitCode;

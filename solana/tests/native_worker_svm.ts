// The Rust integration test (native_client.rs, "worker" mode) owns the SVM, clock
// and synthetic payer. This fixture serves that bank over local HTTP JSON-RPC so the
// actual worker command runs as a separate process with two RPC URLs, then plays the
// cluster's clock: it produces the starting block and moves time to each deadline.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { spawn, spawnSync } from "node:child_process";
import { createInterface } from "node:readline";
import { lstat, mkdir, readdir, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { isAbsolute, join, resolve } from "node:path";
import { type AddressInfo } from "node:net";
import {
  address,
  createKeyPairSignerFromBytes,
  createSolanaRpcFromTransport,
  createTransactionMessage,
  appendTransactionMessageInstructions,
  getAddressEncoder,
  getBase58Decoder,
  getBase64EncodedWireTransaction,
  getProgramDerivedAddress,
  getU64Encoder,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type RpcTransport,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import { fetchMint, fetchToken } from "@solana-program/token";
import { fetchSysvarClock } from "@solana/sysvars";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { createdCurrencyAdmissionV1, prepareNativeDeployment } from "../client/deployment.js";
import { PROGRAM, TOKEN_GATE, type NativeDeploymentAdmissionV1, type NativeExecutablePinV1 } from "../client/native-client.js";
import { executablePinFromChainV1 } from "../client/executable-pin.js";
import { advanceModeFromEnv, leBigInt, planAdvance, PRIME_RANGE } from "../client/advance-planner.js";
import { assertWorkerManifestMatches, checkWorkerBuildFixture, workerBuildConfig } from "./native_worker_build_check.js";

const [phase, directory, tokenArgument] = process.argv.slice(2) as [string, string, string];
const buildCheck = workerBuildConfig(process.env);
const minerDir = process.env.COREMINE_TEST_MINER_DIR;
if (minerDir !== undefined) assert.ok(isAbsolute(minerDir), "COREMINE_TEST_MINER_DIR must be absolute");
const minerExecutable = minerDir === undefined ? join(process.cwd(), "../perp_miner/build/perp-miner") : join(minerDir, "perp-miner");
// The named profile under configs/ that the run deploys; the example profile unless the driver names another.
const profileName = process.env.COREMINE_SOLANA_PROFILE ?? "example-local-profile";
if (!/^[a-z0-9-]+$/.test(profileName)) throw new Error(`Unexpected profile name ${profileName}`);
const exampleProfile = JSON.parse(await readFile(new URL(`../configs/${profileName}.json`, import.meta.url), "utf8")) as
  Record<string, unknown> & { epochBudget: string; name: string; symbol: string };
const tokenProgram = address(tokenArgument);
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");

type RpcResponse = { result?: unknown; error?: unknown };
const pending = new Map<string, (value: RpcResponse) => void>();
let nextId = 1;
const input = createInterface({ input: process.stdin });
input.on("line", (line) => {
  const response = JSON.parse(line) as RpcResponse & { id: string };
  pending.get(String(response.id))?.(response);
});
/** One request to the Rust-owned bank; returns its result or error unchanged. */
function bank(method: string, params: Array<unknown> = []): Promise<RpcResponse> {
  const id = String(nextId++);
  return new Promise((resolve) => {
    pending.set(id, (response) => { pending.delete(id); resolve(response); });
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, method, params },
      (_, value: unknown) => typeof value === "bigint" ? Number(value) : value) + "\n");
  });
}
async function control(method: string, params: Array<unknown> = []): Promise<unknown> {
  const response = await bank(method, params);
  if (!("result" in response)) throw new Error(`Test bank refused ${method}`);
  return response.result;
}
const transport: RpcTransport = async <T>({ payload }: Parameters<RpcTransport>[0]): Promise<T> => {
  const request = payload as { id: string; method: string; params: Array<unknown> };
  return { jsonrpc: "2.0", id: request.id, ...await bank(request.method, request.params) } as T;
};
const rpc = createSolanaRpcFromTransport(transport);
const program = new Program<Solana>(idl, { rpc });

const wallet = await control("testWallet") as { bytes: Array<number> };
const signer = await createKeyPairSignerFromBytes(new Uint8Array(wallet.bytes));
const genesis = getBase58Decoder().decode(new Uint8Array(32).fill(7));
// Short windows so the cluster clock (started 120s behind this machine's) passes the
// commitment deadline in real time too: the native miner waits for its own clock.
const prepared = await prepareNativeDeployment({ ...exampleProfile, founder: signer.address, tokenProgram, genesis,
  workWindow: "10", proofWindow: "100", windowBudget: { sequentialWorkSeconds: "1", seedFinalitySeconds: "1",
    commitInclusionSeconds: "1", boundaryFinalitySeconds: "1", proofGenerationSeconds: "1", finalizedStepSeconds: "1",
    retrySeconds: "0", admissionInclusionSeconds: "1" } });
const epochAddress = async (number: bigint) => (await getProgramDerivedAddress({ programAddress: PROGRAM,
  seeds: [new TextEncoder().encode("native-epoch"), getAddressEncoder().encode(prepared.currency),
    getU64Encoder().encode(number)] }))[0];
const worker = join(directory, "worker");
const stateRoot = join(worker, "state");

type TrustedProgram = { program: string; owner: string; artifactSha256?: string; artifact?: string; codeBase64: string;
  accountBase64: string; programData?: { address: string; accountBase64: string; upgradeAuthority: null } };
/** LiteSVM's embedded programs carry fixed artifact hashes; the locally built ones name the exact-source
 * build artifact the bank fixture installed, which this process reads and hashes itself. */
async function artifactSha256(item: TrustedProgram, role: "mining" | "gate" | "token" | "associated"): Promise<string> {
  assert.ok((item.artifact === undefined) !== (item.artifactSha256 === undefined), "exactly one artifact pin source");
  if (item.artifactSha256 !== undefined) return item.artifactSha256;
  assert.ok(item.artifact);
  if (buildCheck) {
    assert.ok(role === "mining" || role === "gate");
    assert.equal(item.artifact, join(await realpath(buildCheck.sbfDir),
      role === "mining" ? "solana.so" : "coremine_token_gate.so"));
  } else assert.match(item.artifact, /^target\/deploy\/[a-z_]+\.so$/);
  return createHash("sha256").update(await readFile(resolve(item.artifact))).digest("hex");
}
/** Executable pins from the host-provisioned artifact inputs, never from the RPC being admitted. */
async function trustedPrograms() {
  const path = join(directory, "trusted-deployment-inputs.json");
  const stat = await lstat(path);
  assert.ok(stat.isFile() && (stat.mode & 0o077) === 0);
  const inputs = JSON.parse(await readFile(path, "utf8")) as { payer: string; genesis: string;
    programs: Record<"mining" | "gate" | "token" | "associated", TrustedProgram> };
  assert.equal(inputs.payer, signer.address); assert.equal(inputs.genesis, genesis);
  const sha = (base64: string) => `0x${createHash("sha256").update(Buffer.from(base64, "base64")).digest("hex")}`;
  // The pin module computes each pin from the installed account bytes and the artifact; the
  // artifact's independent hash must be the code pin it computes.
  const bytes = (base64: string) => new Uint8Array(Buffer.from(base64, "base64"));
  const pin = async (role: keyof typeof inputs.programs, expected: Address): Promise<NativeExecutablePinV1> => {
    const item = inputs.programs[role];
    assert.equal(item.program, expected);
    const artifact = await artifactSha256(item, role);
    assert.match(artifact, /^[0-9a-f]{64}$/);
    assert.equal(sha(item.codeBase64), `0x${artifact}`, "installed code matches its pinned artifact");
    const owner = address(item.owner);
    const { pin: computed } = await executablePinFromChainV1(expected, { program: { owner, executable: true,
      bytes: bytes(item.accountBase64) }, ...(item.programData ? { programData: { address: address(item.programData.address),
      owner, executable: false, bytes: bytes(item.programData.accountBase64) } } : {}) },
    item.programData ? { code: bytes(item.codeBase64), upgradeAuthority: null } : undefined);
    assert.equal(computed.codeSha256, `0x${artifact}`, "the computed code pin is the artifact's hash");
    return computed;
  };
  return { inputs, programs: { mining: await pin("mining", PROGRAM), gate: await pin("gate", TOKEN_GATE),
    token: await pin("token", tokenProgram), associated: await pin("associated", ASSOCIATED) } };
}

if (phase === "worker-setup") {
  // The founder signs the offline-prepared v3 deployment; the worker never deploys.
  const { value: lifetime } = await rpc.getLatestBlockhash().send();
  const transaction = await signTransactionMessageWithSigners(appendTransactionMessageInstructions([{
    programAddress: prepared.instruction.programAddress, accounts: prepared.instruction.accounts,
    data: new Uint8Array(Buffer.from(prepared.instruction.dataBase64, "base64")) }],
  setTransactionMessageLifetimeUsingBlockhash(lifetime, setTransactionMessageFeePayerSigner(signer,
    createTransactionMessage({ version: 0 })))));
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction), { encoding: "base64" }).send();
  assert.equal((await program.account.nativeCurrency.fetch(prepared.currency)).data.latestEpoch, 0n);
  await writeFile(join(directory, "addresses.json"), JSON.stringify({ currency: prepared.currency,
    epoch: await epochAddress(1n), mint: prepared.mint }), { mode: 0o600 });
  await mkdir(worker, { mode: 0o700 });
  await writeFile(join(worker, "id.json"), JSON.stringify(wallet.bytes), { mode: 0o600 });
  // As tools/deployment-manifest.ts does: the created currency's pin, its earliest start
  // anchored at creation (G-1) and every other field as prepared.
  const created = (await program.account.nativeCurrency.fetch(prepared.currency)).data;
  const trusted = await trustedPrograms();
  const manifest = { ...prepared.admission, immutableCurrencySha256: createdCurrencyAdmissionV1(prepared, created),
    programs: trusted.programs };
  const manifestPath = join(worker, "deployment.json");
  await writeFile(manifestPath, JSON.stringify(manifest), { mode: 0o600 });
  if (buildCheck) {
    const result = await checkWorkerBuildFixture({ config: buildCheck, manifestPath, manifest, programs: trusted.inputs.programs });
    process.stderr.write(`${JSON.stringify({ worker_build_check: result })}\n`);
  }
  await control("testResult", [{ phase, result: { currency: prepared.currency } }]);
  input.close(); process.exit(0);
}
assert.equal(phase, "worker-run");

// Local HTTP JSON-RPC over the owned bank. Test controls are not reachable from it. The
// fixture can make it quote a higher fee for every message (a fee rise) or report less in
// the payer's account than the bank holds (funds spent elsewhere).
let sends = 0, simulations = 0;
let quotedFee: number | undefined, payerCeiling: number | undefined;
const server = createServer((request: IncomingMessage, response: ServerResponse) => {
  const chunks: Array<Buffer> = [];
  request.on("data", (chunk: Buffer) => chunks.push(chunk));
  request.on("end", () => void (async () => {
    const call = JSON.parse(Buffer.concat(chunks).toString("utf8")) as { id: unknown; method: string; params?: Array<unknown> };
    let answer: RpcResponse;
    if (call.method.startsWith("test")) answer = { error: { code: -32601, message: "Method not found" } };
    else if (request.url === "/other-chain" && call.method === "getGenesisHash")
      answer = { result: getBase58Decoder().decode(new Uint8Array(32).fill(8)) };
    else {
      if (call.method === "sendTransaction") sends += 1;
      if (call.method === "simulateTransaction") simulations += 1;
      answer = await bank(call.method, call.params ?? []);
      const value = (answer.result as { value?: unknown } | undefined)?.value;
      if (call.method === "getFeeForMessage" && quotedFee !== undefined && typeof value === "number")
        answer = { result: { ...answer.result as object, value: quotedFee } };
      if (call.method === "getBalance" && payerCeiling !== undefined && call.params?.[0] === signer.address
        && typeof value === "number")
        answer = { result: { ...answer.result as object, value: Math.min(value, payerCeiling) } };
    }
    response.writeHead(200, { "content-type": "application/json" });
    response.end(JSON.stringify({ jsonrpc: "2.0", id: call.id, ...answer }));
  })());
});
await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address() as AddressInfo;
const url = (path: string) => `http://127.0.0.1:${port}/${path}`;

async function configure(name: string, change: { config?: Record<string, unknown>; budget?: Record<string, string>;
  manifest?: (manifest: NativeDeploymentAdmissionV1) => void } = {}) {
  const manifest = JSON.parse(await readFile(join(worker, "deployment.json"), "utf8")) as NativeDeploymentAdmissionV1;
  change.manifest?.(manifest);
  await writeFile(join(worker, `${name}-deployment.json`), JSON.stringify(manifest), { mode: 0o600 });
  const config = { version: 1, rpcUrls: [url("a"), url("b")], keypairPath: "id.json", currency: prepared.currency,
    recipient: signer.address, deploymentManifest: `${name}-deployment.json`,
    budget: { maximumFeeLamports: "100000", maximumRentLamports: "100000000", reserveLamports: "1000000",
      maximumPriorityMicroLamports: "0", ...change.budget },
    minerExecutable, stateRoot: `${name}-state`,
    pollIntervalMs: "20", ...change.config };
  const path = join(worker, `${name}.json`);
  await writeFile(path, JSON.stringify(config), { mode: 0o600 });
  return path;
}
type Run = { done: Promise<{ code: number | null; signal: NodeJS.Signals | null; stdout: string }>;
  running: () => boolean; kill: (signal?: NodeJS.Signals) => void; stderr: () => string };
function run(config: string, action: "start" | "resume" | "status" | "stop" = "start"): Run {
  const child = spawn(process.execPath, ["--import", "tsx", "client/worker.ts", action, "--config", config],
    { stdio: ["ignore", "pipe", "pipe"] });
  let stdout = "", stderr = "", exited = false;
  child.stdout.on("data", (chunk: Buffer) => { stdout += chunk.toString("utf8"); });
  child.stderr.on("data", (chunk: Buffer) => { stderr += chunk.toString("utf8"); process.stderr.write(chunk); });
  return { running: () => !exited, kill: (signal = "SIGKILL") => { child.kill(signal); }, stderr: () => stderr,
    done: new Promise((resolve) => child.on("close", (code, signal) => {
      exited = true; resolve({ code, signal, stdout });
    })) };
}
const document = (stdout: string) => {
  assert.equal(stdout.trim().split("\n").length, 1, `one JSON document: ${stdout}`);
  return JSON.parse(stdout) as Record<string, unknown>;
};

// Each preflight failure refuses before any transaction, with a distinct reason.
const refusals: Array<[string, Parameters<typeof configure>[1]]> = [
  ["rpc_genesis_disagrees", { config: { rpcUrls: [url("a"), url("other-chain")] } }],
  ["genesis_mismatch", { manifest: (manifest) => { manifest.genesis = address("11111111111111111111111111111111"); } }],
  ["deployment_not_admitted", { manifest: (manifest) => { manifest.programs.mining.codeSha256 = `0x${"00".repeat(32)}`; } }],
  ["fee_cap_exceeded", { budget: { maximumFeeLamports: "4999" } }],
  ["insufficient_funds", { budget: { reserveLamports: "10000000000" } }],
];
for (const [reason, change] of refusals) {
  const before = { sends, simulations };
  const result = await run(await configure(reason, change)).done;
  const output = document(result.stdout);
  assert.equal(result.code, 2, result.stdout);
  assert.equal(output.status, "refused"); assert.equal(output.reason, reason, result.stdout);
  assert.deepEqual({ sends, simulations }, before, `${reason} refuses before any transaction`);
  await assert.rejects(lstat(join(worker, `${reason}-state`)), { code: "ENOENT" });
  console.error(JSON.stringify({ worker_refusal: { reason, tokenProgram } }));
}
assert.equal((await program.account.nativeCurrency.fetch(prepared.currency)).data.latestEpoch, 0n);

// Cold start through two consecutive collected epochs. The fixture only moves the cluster
// clock, from chain state and the worker's own records, as block production and time would.
// Each epoch has its own journey directory under the one state root; the next epoch's
// journey runs while the previous one waits for its proof deadline to collect. The run is
// interrupted in turn, each time continuing from the same state root:
//   kill      SIGKILL in the middle of the first epoch's proof; resume.
//   fee-cap   the fee quote rises above the cap mid-proof: the worker refuses the journey's
//             next transaction and exits; resume.
//   funds     the payer's balance drops below one epoch's requirement mid-proof: the first
//             journey finishes its proof, but no second journey opens until funds return.
//   sigterm   SIGTERM while the second epoch's native miner runs (held by a wrapper); start.
//   stop      the stop command while the miner is held again; start, and mine to the limit.
const EPOCHS = 2n;
const ledger = async () => await control("testLedger") as { committed: number; feeLamports: number; rentHeldLamports: number };
const ledgerBefore = await ledger();
const balanceBefore = (await rpc.getBalance(signer.address).send()).value;
// The wrapper holds the miner while `hold-miner` exists, recording its own and its child's
// process ids; both inherit the journey lease, so a stop that orphaned either would leave it held.
// held-miner.pid is the "held" signal: it is published last, by rename, once the child's pid is
// on disk, so a stop that follows it always finds both complete files.
const heldMiner = join(worker, "held-miner");
await writeFile(heldMiner, `#!/bin/sh
if [ -e "${worker}/hold-miner" ]; then
  sleep 600 &
  echo $! > "${worker}/held-sleep.pid.tmp" && mv "${worker}/held-sleep.pid.tmp" "${worker}/held-sleep.pid"
  echo $$ > "${worker}/held-miner.pid.tmp" && mv "${worker}/held-miner.pid.tmp" "${worker}/held-miner.pid"
  wait
fi
exec "${minerExecutable}" "$@"
`, { mode: 0o700 });
const config = await configure("mining", { config: { epochLimit: EPOCHS.toString(), minerExecutable: heldMiner } });
if (buildCheck) await assertWorkerManifestMatches(join(worker, "deployment.json"), join(worker, "mining-deployment.json"));
const journeys = join(worker, "mining-state", "journeys");
const readJson = <T>(path: string) => readFile(path, "utf8").then((text) => JSON.parse(text) as T, () => undefined);
const completedActions = async (path: string) =>
  (await readJson<{ completedActions: Array<string> }>(path))?.completedActions ?? [];
/** The verifier transactions a journey's actual proof needs: the planner's schedule for its uploaded
 * payload's ℓ and r = 2^T mod ℓ, in the mode the worker runs (batched by default; legacy is 56). */
async function plannedAdvances(path: string): Promise<number> {
  const proofData = (await readJson<{ proofData?: string }>(path))?.proofData;
  assert.ok(proofData, `${path} holds the uploaded proof payload`);
  const data = Buffer.from(proofData, "hex");
  const ell = leBigInt(data.subarray(PRIME_RANGE[0], PRIME_RANGE[1]));
  let residual = 1n;
  for (let base = 2n % ell, exponent = data.readBigUInt64LE(PRIME_RANGE[1]); exponent > 0n; exponent >>= 1n, base = base * base % ell)
    if ((exponent & 1n) === 1n) residual = residual * base % ell;
  return planAdvance(ell, residual, advanceModeFromEnv()).length;
}
/** The journey directory that selected epoch `number`, from its own selection record. */
async function journeyOf(number: bigint): Promise<string | undefined> {
  for (const name of await readdir(journeys).catch(() => [] as Array<string>)) {
    const selection = await readJson<{ selected?: { number: string } }>(join(journeys, name, "active-epoch-v1.json"));
    if (selection?.selected?.number === number.toString()) return name;
  }
  return undefined;
}
/** The held wrapper and its child have exited (a zombie awaiting its reaper counts as exited),
 * and no process holds any journey's lease. */
async function minerGone() {
  for (const name of ["held-miner.pid", "held-sleep.pid"]) {
    const pid = Number((await readFile(join(worker, name), "utf8")).trim());
    for (let attempt = 0; ; attempt++) {
      const stat = await readFile(`/proc/${pid}/stat`, "utf8").catch(() => undefined);
      if (stat === undefined || stat.slice(stat.lastIndexOf(")") + 2).startsWith("Z")) break;
      assert.ok(attempt < 40, `the stopped worker's miner process ${pid} still runs`);
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    await rm(join(worker, name));
  }
  for (const name of await readdir(journeys))
    for (const lock of [join(journeys, name, "worker.lock"), join(journeys, name, "mining", "worker.lock")])
      if (await lstat(lock).then(() => true, () => false))
        assert.equal(spawnSync("flock", ["--nonblock", lock, "true"]).status, 0, `${lock} is free after a stop`);
}
const held = () => lstat(join(worker, "held-miner.pid")).then(() => true, () => false);
let now: bigint = (await fetchSysvarClock(rpc)).unixTimestamp;
const warp = async (timestamp: bigint) => {
  assert.ok(timestamp >= now, "the cluster clock only moves forward");
  await control("testWarp", [timestamp]); now = timestamp;
};
const moved = new Map<bigint, { startingBlock: boolean; commitDeadline: boolean; proofDeadline: boolean }>();
for (let number = 1n; number <= EPOCHS; number++)
  moved.set(number, { startingBlock: false, commitDeadline: false, proofDeadline: false });
type Stage = "kill" | "fee-cap" | "funds" | "funds-refusing" | "sigterm" | "stop" | "done";
let stage: Stage = "kill";
let interrupted = false;
/** Proof steps of the first epoch when the current run began. */
let resumedAt = 0;
let mining = run(config);
const runs: Array<Awaited<Run["done"]>> = [];
const firstAdvances = async () => {
  const journey = await journeyOf(1n);
  return journey ? (await completedActions(join(journeys, journey, "mining", "journey.json")))
    .filter((item) => item.startsWith("advance:")).length : 0;
};
for (;;) {
  if (!mining.running()) {
    const finished = await mining.done;
    runs.push(finished);
    if (!interrupted) break;
    interrupted = false;
    const ended = finished.signal === null ? document(finished.stdout) : undefined;
    if (stage === "kill") {
      // The killed worker left its first epoch mid-proof; resume completes it and continues.
      assert.equal(finished.signal, "SIGKILL", finished.stdout);
      stage = "fee-cap";
    } else if (stage === "fee-cap") {
      assert.equal(finished.code, 2, finished.stdout);
      assert.equal(ended!.status, "refused"); assert.equal(ended!.reason, "fee_cap_exceeded");
      assert.equal(ended!.journey, "0001"); assert.deepEqual(ended!.active, ["0001"]);
      quotedFee = undefined;
      stage = "funds";
    } else if (stage === "sigterm" || stage === "stop") {
      assert.equal(finished.code, 0, finished.stdout);
      assert.equal(ended!.status, "stopped"); assert.equal(ended!.reason, "stop_requested");
      assert.equal(ended!.active instanceof Array && ended!.active.includes("0002"), true, finished.stdout);
      await minerGone();
      if (stage === "stop") await rm(join(worker, "hold-miner"));
      stage = stage === "sigterm" ? "stop" : "done";
      // A later start continues the same state root.
      mining = run(config, "start");
      continue;
    }
    resumedAt = await firstAdvances();
    mining = run(config, "resume");
    continue;
  }
  const latest = (await program.account.nativeCurrency.fetch(prepared.currency)).data.latestEpoch;
  for (let number = 1n; number <= EPOCHS && number <= latest; number++) {
    const step = moved.get(number)!;
    const address = await epochAddress(number);
    const epoch = (await program.account.nativeEpoch.fetch(address)).data;
    if (!new Uint8Array(epoch.seed).some(Boolean) && !step.startingBlock) {
      // The bank's starting-block control reads the epoch from addresses.json.
      await writeFile(join(directory, "addresses.json"), JSON.stringify({ currency: prepared.currency,
        epoch: address, mint: prepared.mint }), { mode: 0o600 });
      assert.ok(epoch.startTime + 1n >= now);
      now = BigInt((await control("testEpochHashes", ["available"]) as { timestamp: number }).timestamp);
      step.startingBlock = true;
    }
    const journey = await journeyOf(number);
    const journal = journey ? await completedActions(join(journeys, journey, "mining", "journey.json")) : [];
    if (journal.includes("commit") && !step.commitDeadline) { await warp(epoch.commitDeadline); step.commitDeadline = true; }
    // Collection waits for the proof deadline, after the next epoch has its commitment.
    if (epoch.count >= 1n && !step.proofDeadline && (number === EPOCHS || moved.get(number + 1n)!.commitDeadline)) {
      await warp(epoch.proofDeadline); step.proofDeadline = true;
    }
  }
  const advances = await firstAdvances();
  if (!interrupted && stage === "kill" && advances >= 10) { mining.kill(); interrupted = true; }
  if (!interrupted && stage === "fee-cap" && advances >= resumedAt + 3) {
    quotedFee = 100001; interrupted = true;
  }
  if (stage === "funds" && advances >= resumedAt + 3) {
    // Enough for every remaining transaction of the open journey, not for a new epoch.
    payerCeiling = 50_000_000; stage = "funds-refusing";
  }
  if (stage === "funds-refusing" && mining.stderr().includes('"refusing":{"reason":"insufficient_funds"')) {
    assert.deepEqual(await readdir(journeys), ["0001"], "no epoch starts while funds are short");
    const report = await run(config, "status").done;
    const status = document(report.stdout);
    assert.equal(report.code, 0, report.stdout);
    assert.equal(status.status, "running");
    assert.deepEqual(status.epochs, []);
    assert.equal((status.currentEpoch as Record<string, unknown>).journey, "0001");
    assert.equal((status.currentEpoch as Record<string, unknown>).epochNumber, "1");
    assert.deepEqual(status.budget, { balanceLamports: "50000000", reserveLamports: "1000000",
      budgetLeftLamports: "49000000", epochRequirementLamports: "108000000", newEpochFunded: false });
    // Funds return: the running worker opens the next epoch's journey, whose miner is held.
    await writeFile(join(worker, "hold-miner"), "", { mode: 0o600 });
    payerCeiling = undefined; stage = "sigterm";
  }
  if (!interrupted && (stage === "sigterm" || stage === "stop") && await held()) {
    interrupted = true;
    if (stage === "sigterm") mining.kill("SIGTERM");
    else {
      const stopped = await run(config, "stop").done;
      assert.equal(stopped.code, 0, stopped.stdout);
      assert.equal(document(stopped.stdout).status, "stopped");
      assert.equal(document(stopped.stdout).reason, "stop_requested");
      // stop returns once the worker released the state root; its process ends right after.
      await Promise.race([mining.done, new Promise((_, reject) =>
        setTimeout(() => reject(new Error("the worker still runs after stop returned")), 5000))]);
    }
  }
  await Promise.race([mining.done, new Promise((resolve) => setTimeout(resolve, 25))]);
}
assert.equal(stage, "done", `every interruption happened: ${runs.at(-1)?.stdout}`);
// kill, fee-cap refusal, SIGTERM and stop each end a run; the funds refusal does not.
assert.equal(runs.length, 5);
const result = runs.at(-1)!;
const output = document(result.stdout);
assert.equal(result.code, 0, result.stdout);
assert.equal(output.status, "stopped"); assert.equal(output.reason, "epoch_limit_reached");
assert.equal(output.currency, prepared.currency); assert.equal(output.recipient, signer.address);
const expectedEpochs = [];
for (let number = 1n; number <= EPOCHS; number++) {
  expectedEpochs.push({ journey: number.toString().padStart(4, "0"), epoch: await epochAddress(number),
    epochNumber: number.toString(), outcome: "collected" });
  assert.equal(moved.get(number)!.proofDeadline, true);
}
assert.deepEqual(output.epochs, expectedEpochs);
assert.deepEqual((await readdir(journeys)).sort(), ["0001", "0002"], "the epoch limit opens no further journey");

// Every epoch's claim is collected exactly once across the kill: each journey journal holds
// one commitment, proof, admission, collection and cleanup, and each epoch exactly one claim.
// Every transaction committed in the run is one journal action: nothing was sent twice.
const reward = BigInt(exampleProfile.epochBudget);
let journalActions = 0;
for (let number = 1n; number <= EPOCHS; number++) {
  const epoch = (await program.account.nativeEpoch.fetch(await epochAddress(number))).data;
  assert.equal(epoch.count, 1n); assert.equal(epoch.collectedCount, 1n);
  const name = number.toString().padStart(4, "0");
  const completed = await completedActions(join(journeys, name, "mining", "journey.json"));
  for (const action of ["commit", "begin", "admit", "collect", "close-direct-v1"])
    assert.equal(completed.filter((item) => item === action).length, 1, `${action} of epoch ${number}`);
  assert.equal(completed.filter((item) => item.startsWith("advance:")).length,
    await plannedAdvances(join(journeys, name, "mining", "journey.json")), `verifier steps of epoch ${number}`);
  assert.equal(new Set(completed).size, completed.length, `no action of epoch ${number} repeats`);
  const bootstrap = await completedActions(join(journeys, name, "bootstrap", "epoch-bootstrap-v1.json"));
  // The first epoch is started and seeded by the worker; later ones by the advance that the
  // protocol requires of the previous journey's first transaction after its commitment deadline.
  assert.deepEqual(bootstrap, number === 1n ? ["epoch-start:1", "epoch-seed:1"] : []);
  journalActions += completed.length + bootstrap.length;
}
const ledgerAfter = await ledger();
const committed = ledgerAfter.committed - ledgerBefore.committed;
assert.equal(committed, journalActions, "each committed transaction is exactly one journal action");

// Rewards, fees and rent reconcile exactly. The recipient holds both epochs' budgets and the
// mint issued nothing else. The payer paid one 5000-lamport signature per committed
// transaction (no priority fee, no duplicate or replacement after the kill), and the only rent
// still held is in the epoch accounts the run started and the recipient's token account:
// every commitment, proof and claim account was closed back to the payer.
assert.equal((await program.account.nativeCurrency.fetch(prepared.currency)).data.minedTotal, EPOCHS * reward);
{
  const currency = (await program.account.nativeCurrency.fetch(prepared.currency)).data;
  const text = (bytes: ArrayLike<number>) => new TextDecoder().decode(Uint8Array.from(bytes)).replace(/\0+$/, "");
  assert.deepEqual([text(currency.name), text(currency.symbol)], [exampleProfile.name, exampleProfile.symbol],
    `the deployed currency is the ${profileName} profile's`);
}
assert.equal((await fetchMint(rpc, prepared.mint)).data.supply, EPOCHS * reward);
const destination = (await getProgramDerivedAddress({ programAddress: ASSOCIATED, seeds: [
  getAddressEncoder().encode(signer.address), getAddressEncoder().encode(tokenProgram),
  getAddressEncoder().encode(prepared.mint)] }))[0];
const tokens = (await fetchToken(rpc, destination)).data;
assert.equal(tokens.amount, EPOCHS * reward); assert.equal(tokens.owner, signer.address);
let rentHeld: bigint = (await rpc.getAccountInfo(destination, { encoding: "base64" }).send()).value!.lamports;
const started = (await program.account.nativeCurrency.fetch(prepared.currency)).data.latestEpoch;
for (let number = 1n; number <= started; number++)
  rentHeld += (await rpc.getAccountInfo(await epochAddress(number), { encoding: "base64" }).send()).value!.lamports;
const fees = BigInt(ledgerAfter.feeLamports - ledgerBefore.feeLamports);
assert.equal(fees, BigInt(committed) * 5000n);
assert.equal(BigInt(ledgerAfter.rentHeldLamports - ledgerBefore.rentHeldLamports), rentHeld);
const balanceAfter = (await rpc.getBalance(signer.address).send()).value;
assert.equal(balanceBefore - balanceAfter, fees + rentHeld, "payer debit is exactly fees plus the rent still held");

// status reports totals that match chain state: the ledger's committed transactions and fees,
// the minted rewards, and the payer's balance less the reserve as the budget left.
const report = await run(config, "status").done;
assert.equal(report.code, 0, report.stdout);
const status = document(report.stdout);
assert.equal(status.status, "stopped");
assert.equal(status.currentEpoch, null); assert.deepEqual(status.active, []);
assert.deepEqual(status.epochs, expectedEpochs);
assert.deepEqual(status.totals, { epochsCollected: 2, epochsExpired: 0, transactions: committed, failedTransactions: 0,
  feeLamports: fees.toString(), rewardTokens: tokens.amount.toString() });
assert.deepEqual(status.budget, { balanceLamports: balanceAfter.toString(), reserveLamports: "1000000",
  budgetLeftLamports: (balanceAfter - 1_000_000n).toString(), epochRequirementLamports: "108000000",
  newEpochFunded: true });

// Resuming a finished state root mines nothing more and sends nothing.
const before = { sends, simulations };
const again = await run(config, "resume").done;
assert.equal(again.code, 0, again.stdout);
assert.deepEqual(document(again.stdout).epochs, expectedEpochs);
assert.deepEqual({ sends, simulations }, before);
assert.equal((await rpc.getBalance(signer.address).send()).value, balanceAfter);
console.error(JSON.stringify({ worker_epochs: { tokenProgram, epochs: Number(EPOCHS), startedEpochs: Number(started),
  committed, feeLamports: fees.toString(), rentHeldLamports: rentHeld.toString(), killedAndResumed: true } }));
server.close();
await control("testResult", [{ phase, result: { ...output, committed } }]);
input.close();
process.exit(0);

// The Solana mining worker's command interface: one JSON document on stdout.
// These controls need no chain; the simulator journey is in native_worker_svm.ts.
import test from "node:test";
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { mkdtemp, writeFile, readFile, readdir, rm, chmod, lstat, mkdir, rename, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { generateKeyPair } from "@solana/kit";
import { workerExitCode } from "../client/worker.js";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));

async function worker(...argv: Array<string>): Promise<{ code: number; output: Record<string, unknown> }> {
  return new Promise((resolve, reject) => {
    execFile(process.execPath, ["--import", "tsx", "client/worker.ts", ...argv], { cwd: solana },
      (error, stdout) => {
        if (error && typeof error.code !== "number") return reject(error);
        try {
          resolve({ code: error ? Number(error.code) : 0, output: JSON.parse(stdout) as Record<string, unknown> });
        } catch (thrown) { reject(new Error(`stdout is not one JSON document: ${stdout}`, { cause: thrown })); }
      });
  });
}

async function workerWithStderr(...argv: Array<string>) {
  return new Promise<{ code: number; output: Record<string, unknown>; stderr: string }>((resolve, reject) => {
    execFile(process.execPath, ["--import", "tsx", "client/worker.ts", ...argv], { cwd: solana }, (error, stdout, stderr) => {
      if (error && typeof error.code !== "number") return reject(error);
      resolve({ code: error ? Number(error.code) : 0, output: JSON.parse(stdout) as Record<string, unknown>, stderr });
    });
  });
}

test("worker refuses unsupported arguments with one JSON document", async () => {
  for (const argv of [[], ["mine"], ["start"], ["start", "--config"], ["start", "--config", "a", "--config", "b"],
    ["start", "--config", "a", "extra"], ["start", "--config", "a", "--rpc", "b"]]) {
    const { code, output } = await worker(...argv);
    assert.equal(code, 2);
    assert.equal(output.status, "refused");
    assert.equal(output.reason, "invalid_arguments");
  }
});

const ADDRESS = "11111111111111111111111111111112";
async function privateDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), "coremine-worker-"));
  await chmod(directory, 0o700);
  return directory;
}
/** A complete config whose local inputs are valid; RPC URLs point at a closed port. */
async function configured(directory: string, change: (config: Record<string, unknown>) => void = () => {}) {
  const key = await generateKeyPair(true);
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", key.privateKey));
  const publicKey = new Uint8Array(await crypto.subtle.exportKey("raw", key.publicKey));
  await writeFile(join(directory, "id.json"), JSON.stringify([...pkcs8.slice(-32), ...publicKey]), { mode: 0o600 });
  const pin = { owner: "BPFLoaderUpgradeab1e11111111111111111111111", accountSha256: `0x${"11".repeat(32)}`,
    codeSha256: `0x${"22".repeat(32)}`, programData: { address: ADDRESS, accountSha256: `0x${"33".repeat(32)}`, upgradeAuthority: null } };
  await writeFile(join(directory, "deployment.json"), JSON.stringify({ version: 1, genesis: ADDRESS, currency: ADDRESS,
    mint: ADDRESS, tokenProgram: "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", decimals: 6,
    immutableCurrencySha256: `0x${"44".repeat(32)}`, programs: { mining: pin, gate: pin, token: pin, associated: pin } }), { mode: 0o600 });
  await writeFile(join(directory, "miner"), "#!/bin/sh\nexit 1\n", { mode: 0o700 });
  await chmod(join(directory, "id.json"), 0o600);
  await chmod(join(directory, "miner"), 0o700);
  const config: Record<string, unknown> = {
    version: 1, rpcUrls: ["http://127.0.0.1:1/a", "http://127.0.0.1:1/b"], keypairPath: "id.json",
    currency: ADDRESS, recipient: ADDRESS, deploymentManifest: "deployment.json",
    budget: { maximumFeeLamports: "100000", maximumRentLamports: "100000000", reserveLamports: "1000000",
      maximumPriorityMicroLamports: "0" },
    minerExecutable: "miner", stateRoot: "state",
  };
  change(config);
  const path = join(directory, "worker.json");
  await writeFile(path, JSON.stringify(config), { mode: 0o600 });
  return path;
}

test("worker refuses a malformed config before reading keys or RPC", async () => {
  const directory = await privateDirectory();
  try {
    const cases: Array<(config: Record<string, unknown>) => void> = [
      (config) => { config.version = 2; },
      (config) => { config.extra = true; },
      (config) => { delete config.recipient; },
      (config) => { config.rpcUrls = ["http://127.0.0.1:1/a"]; },
      (config) => { config.rpcUrls = ["http://127.0.0.1:1/a", "http://127.0.0.1:1/a"]; },
      (config) => { config.rpcUrls = ["ftp://127.0.0.1/a", "http://127.0.0.1:1/b"]; },
      (config) => { config.currency = "not-an-address"; },
      (config) => { config.budget = { maximumFeeLamports: "0", maximumRentLamports: "1", reserveLamports: "1", maximumPriorityMicroLamports: "0" }; },
      (config) => { config.budget = { maximumFeeLamports: "01", maximumRentLamports: "1", reserveLamports: "1", maximumPriorityMicroLamports: "0" }; },
      (config) => { config.budget = { maximumFeeLamports: 1, maximumRentLamports: "1", reserveLamports: "1", maximumPriorityMicroLamports: "0" }; },
      (config) => { config.budget = { maximumFeeLamports: "18446744073709551616", maximumRentLamports: "1", reserveLamports: "1", maximumPriorityMicroLamports: "0" }; },
      (config) => { config.requestBudget = { requests: "0", intervalMs: "10000" }; },
      (config) => { config.requestBudget = { requests: 100, intervalMs: "10000" }; },
      (config) => { config.requestBudget = { requests: "100" }; },
    ];
    for (const change of cases) {
      const { code, output } = await worker("start", "--config", await configured(directory, change));
      assert.equal(code, 2);
      assert.equal(output.reason, "invalid_config", JSON.stringify(output));
    }
    const missing = await worker("start", "--config", join(directory, "absent.json"));
    assert.equal(missing.output.reason, "invalid_config");
    await writeFile(join(directory, "broken.json"), "{", { mode: 0o600 });
    assert.equal((await worker("start", "--config", join(directory, "broken.json"))).output.reason, "invalid_config");
    await assert.rejects(lstat(join(directory, "state")), { code: "ENOENT" });
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker refuses unsafe local inputs with distinct reasons before any RPC", async () => {
  const directory = await privateDirectory();
  const reason = async (prepare: (path: string) => Promise<void>) => {
    const path = await configured(directory);
    await prepare(path);
    const { code, output } = await worker("start", "--config", path);
    assert.equal(output.status, "refused");
    assert.equal(code, output.reason === "rpc_unavailable" ? 1 : 2, JSON.stringify(output));
    return output.reason;
  };
  try {
    assert.equal(await reason(async () => { await chmod(join(directory, "id.json"), 0o644); }), "keypair_permissions");
    assert.equal(await reason(async () => {
      await rename(join(directory, "id.json"), join(directory, "real-id.json"));
      await symlink(join(directory, "real-id.json"), join(directory, "id.json"));
    }), "keypair_permissions");
    await rm(join(directory, "real-id.json"));
    assert.equal(await reason(async () => { await rm(join(directory, "id.json")); }), "invalid_keypair");
    assert.equal(await reason(async () => {
      await writeFile(join(directory, "id.json"), JSON.stringify(new Array(63).fill(1)), { mode: 0o600 });
    }), "invalid_keypair");
    assert.equal(await reason(async () => {
      const bytes = JSON.parse(await readFile(join(directory, "id.json"), "utf8")) as Array<number>;
      bytes[40] ^= 1;
      await writeFile(join(directory, "id.json"), JSON.stringify(bytes), { mode: 0o600 });
    }), "signer_not_possessed");
    assert.equal(await reason(async () => { await chmod(join(directory, "miner"), 0o600); }), "miner_unavailable");
    assert.equal(await reason(async () => { await mkdir(join(directory, "state"), { mode: 0o755 }); await chmod(join(directory, "state"), 0o755); }),
      "state_root_unsafe");
    await rm(join(directory, "state"), { recursive: true });
    assert.equal(await reason(async () => { await symlink(directory, join(directory, "state")); }), "state_root_unsafe");
    await rm(join(directory, "state"));
    assert.equal(await reason(async () => { await writeFile(join(directory, "deployment.json"), "{", { mode: 0o600 }); }),
      "invalid_deployment_manifest");
    // Every local input is valid: the first RPC call fails on the closed port.
    assert.equal(await reason(async () => {}), "rpc_unavailable");
    await assert.rejects(lstat(join(directory, "state")), { code: "ENOENT" });
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker resumes only its own state root, one worker at a time, before any RPC", async () => {
  const directory = await privateDirectory();
  // A refusal that waiting can cure (a held lock, an endpoint down) exits 1, which systemd
  // restarts; one that needs an operator exits 2 and stays stopped (RestartPreventExitStatus=2).
  const TRANSIENT = ["state_root_locked", "rpc_unavailable"];
  const refused = async (...argv: Array<string>) => {
    const { code, output } = await worker(...argv);
    assert.equal(output.status, "refused");
    assert.equal(code, TRANSIENT.includes(output.reason as string) ? 1 : 2, JSON.stringify(output));
    return output.reason;
  };
  try {
    let path = await configured(directory, (config) => { config.payer = "11111111111111111111111111111113"; });
    assert.equal(await refused("start", "--config", path), "payer_mismatch");
    path = await configured(directory);
    // resume needs a worker state left by an earlier start; it never creates one.
    assert.equal(await refused("resume", "--config", path), "no_worker_state");
    await assert.rejects(lstat(join(directory, "state")), { code: "ENOENT" });
    await mkdir(join(directory, "state"), { mode: 0o700 });
    assert.equal(await refused("resume", "--config", path), "no_worker_state");
    // A state root kept by another currency, payer, recipient, deployment or budget is not adopted.
    await writeFile(join(directory, "state", "worker-state-v1.json"), JSON.stringify({ version: 1,
      binding: "00".repeat(32), kind: "native-worker-v1", completedActions: [], next: 1, active: [], epochs: [] }), { mode: 0o600 });
    assert.equal(await refused("start", "--config", path), "state_root_mismatch");
    assert.equal(await refused("resume", "--config", path), "state_root_mismatch");
    await rm(join(directory, "state", "worker-state-v1.json"));
    // A live worker holds the state root; a second one refuses.
    await writeFile(join(directory, "state", "worker.lock"), "", { mode: 0o600 });
    const holder = spawn("flock", ["--exclusive", join(directory, "state", "worker.lock"), "sleep", "30"],
      { stdio: "ignore", detached: true });
    try {
      await new Promise((resolve) => setTimeout(resolve, 200));
      assert.equal(await refused("start", "--config", path), "state_root_locked");
    } finally { process.kill(-holder.pid!, "SIGKILL"); }
    // With the lock free (flock and its sleep both gone), every local input is valid:
    // the first RPC call fails on the closed port.
    await new Promise((resolve) => holder.once("close", resolve));
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(await refused("start", "--config", path), "rpc_unavailable");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker refuses an epoch limit that is not a positive canonical decimal", async () => {
  const directory = await privateDirectory();
  try {
    for (const epochLimit of ["0", "01", 2, "-1", "x"]) {
      const { code, output } = await worker("start", "--config", await configured(directory, (config) => {
        config.epochLimit = epochLimit;
      }));
      assert.equal(code, 2);
      assert.equal(output.reason, "invalid_config", JSON.stringify(output));
    }
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker stop with no worker running reports not_running and creates no state", async () => {
  const directory = await privateDirectory();
  try {
    const path = await configured(directory);
    for (let round = 0; round < 2; round++) {
      const { code, output } = await worker("stop", "--config", path);
      assert.equal(code, 0, JSON.stringify(output));
      assert.equal(output.status, "stopped");
      assert.equal(output.reason, "not_running");
      await assert.rejects(lstat(join(directory, "state")), { code: "ENOENT" });
    }
    // An existing state root is left exactly as it was: no stop request lingers for a later start.
    await mkdir(join(directory, "state"), { mode: 0o700 });
    const { output } = await worker("stop", "--config", path);
    assert.equal(output.reason, "not_running");
    assert.deepEqual((await readdir(join(directory, "state"))).filter((name) => name !== "worker.lock"), []);
    for (const argv of [["stop"], ["status"], ["stop", "--config", path, "extra"]])
      assert.equal((await worker(...argv)).output.reason, "invalid_arguments");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker status needs a state root with worker state", async () => {
  const directory = await privateDirectory();
  try {
    const path = await configured(directory);
    const { code, output } = await worker("status", "--config", path);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.reason, "no_worker_state");
    await assert.rejects(lstat(join(directory, "state")), { code: "ENOENT" });
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker status counts landed failed transactions apart from completed ones, with every fee", async () => {
  const directory = await privateDirectory();
  try {
    const path = await configured(directory);
    // A start over an existing state root writes its worker state before the first RPC call.
    await mkdir(join(directory, "state"), { mode: 0o700 });
    assert.equal((await worker("start", "--config", path)).output.reason, "rpc_unavailable");
    const statePath = join(directory, "state", "worker-state-v1.json");
    const state = JSON.parse(await readFile(statePath, "utf8")) as Record<string, unknown>;
    await writeFile(statePath, JSON.stringify({ ...state, next: 2, active: ["0001"] }), { mode: 0o600 });
    const journey = join(directory, "state", "journeys", "0001");
    await mkdir(join(journey, "bootstrap"), { recursive: true, mode: 0o700 });
    await mkdir(join(journey, "mining"), { recursive: true, mode: 0o700 });
    await writeFile(join(journey, "bootstrap", "epoch-bootstrap-v1.json"), JSON.stringify({
      completedActions: ["epoch-start:1"], feeLamports: "5000" }), { mode: 0o600 });
    // A transaction sent but not yet journaled (a stop during the proof upload): status names it,
    // so a reconciliation can count it apart from the journaled totals.
    const sent = "5j4NAXPQKuZHF1aGmFJiiHxH2SnGbSCCYcE2fPYiD19bF7GEYLTDWUj29yjy1AmiBhEkYqe7owXhLaBTU4xaBHsv";
    await writeFile(join(journey, "mining", "journey.json"), JSON.stringify({
      completedActions: ["commit", "advance:0"], failedActions: ["advance:0"], feeLamports: "15000",
      pending: { action: "advance:1", signature: sent, wireBase64: "AA==", lastValidBlockHeight: "9" } }), { mode: 0o600 });
    const { code, output } = await worker("status", "--config", path);
    assert.equal(code, 0, JSON.stringify(output));
    const totals = output.totals as Record<string, unknown>;
    assert.equal(totals.transactions, 3);
    assert.equal(totals.failedTransactions, 1);
    assert.equal(totals.feeLamports, "20000");
    const [active] = output.active as Array<Record<string, unknown>>;
    assert.equal(active?.failedTransactions, 1);
    assert.equal(active?.pending, true);
    assert.deepEqual(active?.pendingSignatures, [sent]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

/** A JSON-RPC endpoint that knows only getBalance (a fixed balance) and getAccountInfo (no
 * account): every epoch account is gone, as after anyone's permissionless close_native_epoch. */
async function closedEpochRpc(balance: number) {
  let rateLimited = 0;
  const { createServer } = await import("node:http");
  let requests = 0;
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk: string) => { body += chunk; });
    request.on("end", () => {
      // A public endpoint's rate limit: the first requests are refused with HTTP 429.
      if (++requests <= rateLimited) {
        response.statusCode = 429;
        response.setHeader("retry-after", "1");
        response.end(JSON.stringify({ jsonrpc: "2.0", error: { code: 429, message: "Too many requests" } }));
        return;
      }
      const { id, method } = JSON.parse(body) as { id: unknown; method: string };
      const answer = method === "getBalance" ? { result: { context: { slot: 9 }, value: balance } }
        : method === "getAccountInfo" ? { result: { context: { slot: 9 }, value: null } }
          : { error: { code: -32601, message: "Method not found" } };
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify({ jsonrpc: "2.0", id, ...answer }));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = (server.address() as { port: number }).port;
  return { urls: [`http://127.0.0.1:${port}/a`, `http://127.0.0.1:${port}/b`],
    /** Refuses the next `count` requests with HTTP 429. */
    limit: (count: number) => { rateLimited = requests + count; },
    close: () => new Promise((resolve) => server.close(resolve)) };
}

test("worker status keeps the budget when a collected epoch's account is closed, and names that epoch", async () => {
  const directory = await privateDirectory();
  const rpc = await closedEpochRpc(250_000_000);
  try {
    const path = await configured(directory, (config) => { config.rpcUrls = rpc.urls; });
    await mkdir(join(directory, "state"), { mode: 0o700 });
    assert.equal((await worker("start", "--config", path)).output.reason, "rpc_unavailable");
    const statePath = join(directory, "state", "worker-state-v1.json");
    const state = JSON.parse(await readFile(statePath, "utf8")) as Record<string, unknown>;
    await writeFile(statePath, JSON.stringify({ ...state, next: 2, active: [],
      epochs: [{ journey: "0001", epoch: ADDRESS, epochNumber: "7", outcome: "collected" }] }), { mode: 0o600 });
    const { code, output } = await worker("status", "--config", path);
    assert.equal(code, 0, JSON.stringify(output));
    assert.equal(output.chainError, undefined, JSON.stringify(output));
    assert.deepEqual(output.budget, { balanceLamports: "250000000", reserveLamports: "1000000",
      budgetLeftLamports: "249000000", newEpochFunded: true,
      // One epoch's requirement: 70 transactions at the fee cap (start, seed, commitment, the 63
      // proof inclusions, collection and the three-close cleanup a real validator fell back to),
      // the rent cap and the reserve.
      epochRequirementLamports: (70n * 100_000n + 100_000_000n + 1_000_000n).toString() });
    const totals = output.totals as Record<string, unknown>;
    assert.equal(totals.epochsCollected, 1);
    // No reward is made up for an epoch whose account is gone.
    assert.equal(totals.rewardTokens, undefined);
    assert.deepEqual(totals.rewardsUnavailable, ["7"]);
  } finally {
    await rpc.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test("worker waits out a public endpoint's rate limit (HTTP 429) instead of failing", async () => {
  const directory = await privateDirectory();
  const rpc = await closedEpochRpc(250_000_000);
  try {
    const path = await configured(directory, (config) => { config.rpcUrls = rpc.urls; });
    await mkdir(join(directory, "state"), { mode: 0o700 });
    const statePath = join(directory, "state", "worker-state-v1.json");
    // A worker state for this config, as a first start writes it before preflight.
    assert.equal((await worker("start", "--config", path)).output.reason, "rpc_unavailable");
    const state = JSON.parse(await readFile(statePath, "utf8")) as Record<string, unknown>;
    await writeFile(statePath, JSON.stringify({ ...state, next: 2, active: [],
      epochs: [{ journey: "0001", epoch: ADDRESS, epochNumber: "7", outcome: "collected" }] }), { mode: 0o600 });
    rpc.limit(3);
    const { code, output, stderr } = await workerWithStderr("status", "--config", path);
    assert.equal(code, 0, JSON.stringify(output));
    assert.equal(output.chainError, undefined, JSON.stringify(output));
    assert.equal((output.budget as Record<string, unknown>).balanceLamports, "250000000");
    // Each busy answer is reported on stderr, so an operator can see the endpoint's rate limit.
    const retries = stderr.split("\n").filter(Boolean).map((line) => JSON.parse(line) as Record<string, any>)
      .filter((line) => line.rpcRetry);
    assert.equal(retries.length, 3);
    assert.deepEqual(retries.map((line) => line.rpcRetry.status), [429, 429, 429]);
  } finally {
    await rpc.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test("exit codes: systemd restarts what waiting cures and leaves an operator's decision stopped", () => {
  const code = (status: string, reason?: string) =>
    workerExitCode({ version: 1, family: "solana", status: status as never, ...(reason ? { reason } : {}) });
  assert.equal(code("stopped", "stop_requested"), 0);
  assert.equal(code("stopped", "epoch_limit_reached"), 0);
  assert.equal(code("failed", "mining_failed"), 1);
  assert.equal(code("refused", "rpc_unavailable"), 1);
  assert.equal(code("refused", "state_root_locked"), 1);
  for (const reason of ["insufficient_funds", "fee_cap_exceeded", "genesis_mismatch", "deployment_not_admitted",
    "invalid_config", "keypair_permissions"]) assert.equal(code("refused", reason), 2, reason);
  // A paused journey waits for journey control; restarting the worker cannot resume it.
  assert.equal(code("paused", "journey_paused"), 2);
});

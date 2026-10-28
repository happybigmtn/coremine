import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, mkdir, writeFile, rm, readdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { createHash } from "node:crypto";
import { address, getProgramDerivedAddress } from "@solana/kit";
import { createClaimCostReader, helperTerms, readClaimJournalProfile } from "../client/claim-cost-reader.js";
import { loadClaimCostInputs, quoteCadenceOptions } from "../client/claim-cost.js";
import { admissionFixture, addressBytes } from "./admission-fixture.js";
import { runNativeWorkerCommandV1 } from "../client/worker.js";
import { PROGRAM } from "../client/native-client.js";

test("production quote reader only reads RPC accounts and fees and has no signer", async (t) => {
  const f = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  f.serveChain();
  let signatures = 0;
  t.mock.method(crypto.subtle, "sign", () => { signatures++; throw new Error("quote signed"); });
  const reader = createClaimCostReader({ rpc: f.rpc, network: "devnet", currency: f.currency,
    recipient: address("11111111111111111111111111111112") });
  assert.deepEqual(reader.accountSizes(), { commitment: 160, verification: 2280, claim: 168, tokenAccount: 165 });
  const inputs = await loadClaimCostInputs(reader, { mode: "legacy", capMicroLamports: 0n,
    workWindow: 10, proofWindow: 14, sequentialWorkSeconds: 1, seedFinalitySeconds: 1 });
  assert.equal(inputs.lamportsPerSignature, 5000n);
  assert.equal(inputs.rent.refundablePerClaimLamports, 3_000_000n);
  assert.equal(inputs.reward.nextEpochBudget, 2n);
  assert.equal(inputs.reward.meanClaimants, 1);
  assert.equal(inputs.reward.claimantsSource, "none");
  const quotes = quoteCadenceOptions(inputs, { now: 5n, phase: 0n });
  assert.ok(quotes.every((quote) => quote.rewardPerClaimBaseUnits === null));
  assert.equal(signatures, 0); assert.deepEqual(f.sent, []);
  assert.ok(f.requests.every((method) => ["getAccountInfo", "getMultipleAccounts", "getLatestBlockhash",
    "getFeeForMessage", "getRecentPrioritizationFees", "getMinimumBalanceForRentExemption"].includes(method)));
});

test("helper terms come from the recipient and payer's registered account", async () => {
  const f = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  f.serveChain();
  const recipient = address("11111111111111111111111111111112");
  const payer = address("11111111111111111111111111111113");
  const [key, bump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [new TextEncoder().encode("native-helper"), addressBytes(f.currency), addressBytes(recipient), addressBytes(payer)] });
  assert.equal(await helperTerms(f.rpc, f.currency, recipient, payer), null);
  const record = { currency: f.currency, recipient, helper: payer, used: 9n, maxClaims: 10n,
    expires: 2_700n, bump, padding: new Array<number>(7).fill(0) };
  f.setAccount(key, PROGRAM, false, new Uint8Array(await f.program.coder.accounts.encode("nativeHelper", record)));
  assert.deepEqual(await helperTerms(f.rpc, f.currency, recipient, payer), { used: 9n, maxClaims: 10n, expires: 2_700n });
  f.setAccount(key, PROGRAM, false, new Uint8Array(await f.program.coder.accounts.encode("nativeHelper", { ...record, recipient: payer })));
  await assert.rejects(helperTerms(f.rpc, f.currency, recipient, payer), /domain/);
  assert.deepEqual(f.sent, []);
});

test("journal cost profile uses chosen limits, starter share and actual admissions", async () => {
  const directory = await mkdtemp(join(tmpdir(), "cadence-journals-"));
  try {
    const put = async (journey: string, path: string, value: unknown) => {
      const file = join(directory, "journeys", journey, path);
      await mkdir(dirname(file), { recursive: true });
      await writeFile(file, JSON.stringify(value));
    };
    await put("0001", "bootstrap/epoch-bootstrap-v1.json", { completedActions: ["epoch-start:1"] });
    await put("0001", "mining/journey.json", { completedActions: ["commit", "admit"], computeUnitLimits: { commit: 1100, "close-direct-v1": 9000 } });
    await put("0001", "active-epoch-v1.json", { selected: { number: "1" } });
    await put("0002", "mining/journey.json", { completedActions: ["commit"], computeUnitLimits: { commit: 2200 } });
    const profile = await readClaimJournalProfile(directory, ["0001", "0002"]);
    assert.equal(profile.starterFraction, 0.5);
    assert.deepEqual([...profile.minedEpochs], ["1"]);
    assert.equal(profile.nonAdvanceComputeUnits?.[0], 2200);
    assert.equal(profile.nonAdvanceComputeUnits?.at(-1), 9000);
    assert.equal(profile.nonAdvanceComputeUnits?.[1], 1_400_000);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("quote command works without keypair or miner files and never creates worker state", async (t) => {
  const f = await admissionFixture(address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), false);
  f.serveChain();
  const directory = await mkdtemp(join(tmpdir(), "cadence-quote-command-"));
  const reads = new Set(["getGenesisHash", "getAccountInfo", "getMultipleAccounts", "getLatestBlockhash",
    "getFeeForMessage", "getRecentPrioritizationFees", "getMinimumBalanceForRentExemption"]);
  let signing = 0;
  t.mock.method(crypto.subtle, "sign", () => { signing++; throw new Error("quote attempted signing"); });
  t.mock.method(globalThis, "fetch", async (input: string | URL | Request, init?: RequestInit) => {
    const text = typeof init?.body === "string" ? init.body : input instanceof Request ? await input.text() : "";
    const payload: unknown = JSON.parse(text);
    assert.ok(typeof payload === "object" && payload !== null && "method" in payload && typeof payload.method === "string"
      && "id" in payload);
    const params = "params" in payload ? payload.params : [];
    assert.ok(Array.isArray(params));
    assert.ok(reads.has(payload.method), `unexpected RPC ${payload.method}`);
    const factory: unknown = Reflect.get(f.rpc, payload.method);
    assert.ok(typeof factory === "function");
    const request: unknown = Reflect.apply(factory, f.rpc, params);
    assert.ok(typeof request === "object" && request !== null && "send" in request && typeof request.send === "function");
    const result: unknown = await Reflect.apply(request.send, request, []);
    return new Response(JSON.stringify({ jsonrpc: "2.0", id: payload.id, result },
      (_, value: unknown) => typeof value === "bigint" ? Number(value) : value), { headers: { "content-type": "application/json" } });
  });
  try {
    await writeFile(join(directory, "deployment.json"), JSON.stringify(f.pins));
    const recipient = f.options.deploymentAdmission.currency;
    const payer = address("11111111111111111111111111111113");
    const [helperAddress, bump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [new TextEncoder().encode("native-helper"), addressBytes(f.currency), addressBytes(recipient), addressBytes(payer)] });
    f.setAccount(helperAddress, PROGRAM, false, new Uint8Array(await f.program.coder.accounts.encode("nativeHelper", {
      currency: f.currency, recipient, helper: payer, used: 9n, maxClaims: 10n,
      expires: 2_700n, bump, padding: new Array<number>(7).fill(0) })));
    const config = { version: 1,
      rpcUrls: ["http://quote.invalid/a", "http://quote.invalid/b"], keypairPath: "never-created.json",
      minerExecutable: "never-created", currency: f.currency, recipient, payer,
      deploymentManifest: "deployment.json", stateRoot: "state",
      cadence: { claimsPerDay: "4", phaseSeconds: "0" },
      budget: { maximumFeeLamports: "100000", maximumRentLamports: "100000000", reserveLamports: "0", maximumPriorityMicroLamports: "0" } };
    await writeFile(join(directory, "worker.json"), JSON.stringify(config));
    const result = await runNativeWorkerCommandV1(["quote", "--config", join(directory, "worker.json")]);
    assert.equal(result.output.status, "stopped", JSON.stringify(result.output));
    assert.equal(result.output.action, "quote");
    assert.equal(result.output.payer, payer);
    assert.ok(result.output.costQuote); assert.ok(Array.isArray(result.output.cadenceOptions));
    assert.deepEqual(result.output.helperQuota, { used: "9", maxClaims: "10", expires: "2700",
      remaining: "1", estimatedDaysRemaining: 0.25 });
    assert.deepEqual((await readdir(directory)).sort(), ["deployment.json", "worker.json"]);

    await mkdir(join(directory, "state"), { mode: 0o700 });
    const statePath = join(directory, "state", "worker-state-v1.json");
    const history = { version: 1, kind: "native-worker-v1", completedActions: [], next: 1, active: [], epochs: [] };
    await writeFile(statePath, JSON.stringify({ ...history, binding: "00".repeat(32) }));
    const unrelated = await runNativeWorkerCommandV1(["quote", "--config", join(directory, "worker.json")]);
    assert.equal(unrelated.output.status, "refused");
    assert.equal(unrelated.output.reason, "state_root_mismatch");
    const binding = createHash("sha256").update(JSON.stringify({ kind: "native-worker-v1",
      currency: config.currency, recipient: config.recipient, payer: config.payer,
      deploymentAdmission: f.pins, budget: config.budget })).digest("hex");
    await writeFile(statePath, JSON.stringify({ ...history, binding }));
    const matching = await runNativeWorkerCommandV1(["quote", "--config", join(directory, "worker.json")]);
    assert.equal(matching.output.status, "stopped", JSON.stringify(matching.output));
    assert.equal(matching.output.action, "quote");
    assert.equal(signing, 0); assert.deepEqual(f.sent, []);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

// Explicit network check, intentionally outside tests/*.test.ts. Run on miner-06:
// node --import tsx tests/claim-cost-devnet.ts
import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { address, createDefaultRpcTransport, createSolanaRpcFromTransport, type RpcTransport } from "@solana/kit";
import deployment from "../deployments/devnet.json" with { type: "json" };
import { createClaimCostReader } from "../client/claim-cost-reader.js";
import { cadencePhase } from "../client/cadence.js";
import { loadClaimCostInputs, quoteCadenceOptions } from "../client/claim-cost.js";

test("devnet quote uses only RPC reads and never signs", async (t) => {
  const methods: string[] = [], refused: string[] = [];
  let signingCalls = 0;
  t.mock.method(crypto.subtle, "sign", () => { signingCalls++; throw new Error("quote attempted to sign"); });
  const reads = new Set(["getGenesisHash", "getAccountInfo", "getMultipleAccounts", "getLatestBlockhash",
    "getFeeForMessage", "getRecentPrioritizationFees", "getMinimumBalanceForRentExemption"]);
  const transport = createDefaultRpcTransport({ url: process.env.COREMINE_DEVNET_RPC ?? "https://api.devnet.solana.com" });
  const spy: RpcTransport = async <TResponse>(config: Parameters<RpcTransport>[0]): Promise<TResponse> => {
    const payload: unknown = config.payload;
    assert.ok(typeof payload === "object" && payload !== null && "method" in payload && typeof payload.method === "string");
    methods.push(payload.method);
    if (!reads.has(payload.method)) { refused.push(payload.method); throw new Error(`non-read RPC ${payload.method}`); }
    return transport<TResponse>(config);
  };
  const rpc = createSolanaRpcFromTransport(spy);
  assert.equal(await rpc.getGenesisHash().send(), deployment.genesisHash);
  const recipient = address(process.env.COREMINE_QUOTE_RECIPIENT ?? deployment.founder);
  const reader = createClaimCostReader({ rpc, network: "devnet", currency: address(deployment.currency), recipient });
  const inputs = await loadClaimCostInputs(reader, { mode: "batched", capMicroLamports: 0n,
    workWindow: deployment.workWindowSeconds, proofWindow: deployment.proofWindowSeconds,
    sequentialWorkSeconds: 120, seedFinalitySeconds: 30, programHash: deployment.miningProgram });
  const now = await reader.nowSeconds();
  const quotes = quoteCadenceOptions(inputs, { now, phase: cadencePhase(deployment.genesisHash, deployment.currency, recipient) });
  assert.equal(inputs.lamportsPerSignature, 5_000n);
  assert.equal(inputs.priority.effectiveMicroLamports, 0n);
  const sizes = reader.accountSizes();
  const [commitment, verification, claim] = await Promise.all(
    [sizes.commitment, sizes.verification, sizes.claim].map((size) => rpc.getMinimumBalanceForRentExemption(BigInt(size)).send()));
  assert.deepEqual(inputs.rent.parts, { commitment, verification, claim });
  assert.equal(inputs.rent.refundablePerClaimLamports, commitment + verification + claim);
  assert.deepEqual(refused, []); assert.equal(signingCalls, 0);
  const receipt = { version: 1, genesis: deployment.genesisHash, currency: deployment.currency, measuredAt: now,
    lambda: inputs.lamportsPerSignature, p: inputs.priority.effectiveMicroLamports,
    rent: inputs.rent.refundablePerClaimLamports, rentParts: inputs.rent.parts, accountSizes: sizes,
    designRentBaseline: 15_036_800n, B: inputs.reward.nextEpochBudget,
    claimantMean: inputs.reward.meanClaimants, T: inputs.txs.total, rpcMethods: [...new Set(methods)].sort(),
    refusedRpcMethods: refused, signingCalls, quotes };
  const output = resolve(process.env.COREMINE_QUOTE_RECEIPT ?? "../docs/evidence/claim-cadence-devnet.json");
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, JSON.stringify(receipt, (_, value: unknown) => typeof value === "bigint" ? String(value) : value, 2) + "\n",
    { flag: "wx" });
});

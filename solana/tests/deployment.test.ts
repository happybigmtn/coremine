import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { Program } from "@anchor-lang/core";
import { getAddressEncoder, getProgramDerivedAddress } from "@solana/kit";
import example from "../configs/prrp-independent-local-planning.json" with { type: "json" };
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { prepareNativeDeployment } from "../client/deployment.js";
import { PROGRAM, TOKEN_GATE } from "../client/native-client.js";

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

test("unsigned profile preserves exact native ABI, supply units and finalized dependency budgets", async () => {
  const prepared = await prepareNativeDeployment(example);
  assert.equal(prepared.windows.liveQualification, "UNQUALIFIED");
  assert.equal(prepared.windows.proofInclusions, 96);
  assert.equal(prepared.windows.interveningFinalizedDependencies, 95);
  assert.equal(prepared.windows.declaredWorkBudgetSeconds, "420");
  assert.equal(prepared.windows.declaredProofBudgetSeconds, "1965");
  assert.equal(
    prepared.windows.finalityPolicy,
    "finalized-with-durable-same-bank-read-fences",
  );
  assert.equal(prepared.windows.collectionExpiry, null);
  assert.deepEqual(prepared.units, {
    decimals: 6,
    minedLifetime: "291666666602500",
    airdropCeiling: "15350877192982",
    combinedCeiling: "307017543795482",
  });
  assert.equal(
    prepared.currency,
    (
      await getProgramDerivedAddress({
        programAddress: PROGRAM,
        seeds: [
          new TextEncoder().encode("native-currency"),
          getAddressEncoder().encode(prepared.founder),
          Buffer.from(example.identity.slice(2), "hex"),
        ],
      })
    )[0],
  );
  assert.equal(
    prepared.supply,
    (
      await getProgramDerivedAddress({
        programAddress: TOKEN_GATE,
        seeds: [
          new TextEncoder().encode("native-supply"),
          getAddressEncoder().encode(prepared.currency),
        ],
      })
    )[0],
  );
  const decoded: unknown = new Program<Solana>(idl, {
    rpc: createSolanaRpcFromTransport(async () => {
      throw new Error("No RPC allowed");
    }),
  }).coder.instruction.decode(
    Buffer.from(prepared.instruction.dataBase64, "base64"),
  );
  assert.ok(
    object(decoded) && object(decoded.data) && object(decoded.data.parameters),
  );
  assert.equal(decoded.name, "createCurrency");
  assert.equal(decoded.data.parameters.epochBudget, 41666666666n);
  assert.equal(decoded.data.parameters.workWindow, 3600n);
  assert.equal(decoded.data.parameters.proofWindow, 7200n);
  assert.deepEqual(
    decoded.data.parameters.identity,
    Array.from(Buffer.from(example.identity.slice(2), "hex")),
  );
  const { sha256, ...body } = prepared;
  assert.equal(
    sha256,
    createHash("sha256").update(JSON.stringify(body)).digest("hex"),
  );
  assert.ok(!("signatures" in prepared));
});

test("different independent configuration changes native domain, ABI and supply without claiming shared supply", async () => {
  const a = await prepareNativeDeployment(example);
  const b = await prepareNativeDeployment({
    ...example,
    label: "Copper independent",
    identity: "0x" + "43".repeat(32),
    name: "Copper",
    symbol: "COP",
    tokenProgram: "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
    epochBudget: "9",
    eraLength: "3",
    airdropCeiling: "7",
  });
  assert.notEqual(a.currency, b.currency);
  assert.notEqual(a.supply, b.supply);
  assert.notEqual(a.sha256, b.sha256);
  assert.notEqual(a.instruction.dataBase64, b.instruction.dataBase64);
  assert.equal(b.units.combinedCeiling, "55");
  assert.equal(b.mode, "independent-native");
  assert.equal(b.windows.liveQualification, "UNQUALIFIED");
});

test("profile rejects rounded/ambiguous integers, unsafe native domain and unsupported shared mode", async () => {
  for (const bad of [
    1,
    1.5,
    true,
    "01",
    "1.0",
    "1e3",
    "-1",
    " 1",
    (1n << 64n).toString(),
  ]) {
    await assert.rejects(
      prepareNativeDeployment({ ...example, epochBudget: bad }),
    );
  }
  for (const mutation of [
    { mode: "shared" },
    { globalSupply: true },
    { format: "future-unknown" },
    { decimals: "20" },
    { epochBudget: "0" },
    { workWindow: "0" },
    { eraLength: "0" },
    { squarings: (1n << 63n).toString() },
    { earliestStart: ((1n << 63n) - 1n).toString() },
    {
      epochBudget: (1n << 63n).toString(),
      eraLength: "1",
      airdropCeiling: "1",
    },
    { modulus: "0x" + "ff".repeat(255) + "fe" },
    { identity: "0x" + "aa".repeat(31) },
    { name: "x".repeat(65) },
    { symbol: "aa\0bb" },
    { founder: example.mint },
    { tokenProgram: "11111111111111111111111111111111" },
  ])
    await assert.rejects(prepareNativeDeployment({ ...example, ...mutation }));
});

test("toy windows cannot pass declared finalized scheduling budget and larger numbers never grant qualification", async () => {
  await assert.rejects(
    prepareNativeDeployment({
      ...example,
      workWindow: "10",
      proofWindow: "14",
    }),
    /95 finalized dependencies/,
  );
  await assert.rejects(
    prepareNativeDeployment({
      ...example,
      windowBudget: { ...example.windowBudget, finalizedStepSeconds: "0" },
    }),
    /must be positive/,
  );
  const exact = await prepareNativeDeployment({
    ...example,
    workWindow: "421",
    proofWindow: "1966",
  });
  assert.equal(exact.windows.liveQualification, "UNQUALIFIED");
  assert.ok(
    exact.remainingAdmission.some((x) => x.includes("live work/proof")),
  );
  await assert.rejects(
    prepareNativeDeployment({ ...example, proofWindow: "1964" }),
    /must exceed declared design budgets/,
  );
});

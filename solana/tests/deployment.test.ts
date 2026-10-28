import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { BorshInstructionCoder } from "@anchor-lang/core";
import {
  AccountRole,
  address,
  getAddressEncoder,
  getBase58Encoder,
  getProgramDerivedAddress,
} from "@solana/kit";
import example from "../configs/example-local-profile.json" with { type: "json" };
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { createdCurrencyAdmissionV1, prepareNativeDeployment } from "../client/deployment.js";
import { PROGRAM, TOKEN_GATE, nativeDeploymentCurrencyHashV1 } from "../client/native-client.js";

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
const seed = (value: string) => new TextEncoder().encode(value);
// The raw IDL coder reports on-wire snake_case names.
const coder = new BorshInstructionCoder(idl as Solana);

test("unsigned v3 profile preserves exact native ABI, PDAs, supply units and finalized dependency budgets", async () => {
  const prepared = await prepareNativeDeployment(example);
  assert.equal(prepared.windows.liveQualification, "UNQUALIFIED");
  // begin + ceil(1168/256) = 5 uploads + 56 verifier steps (1 + ceil(64/3) + 1 + ceil(256/8)) + admission.
  assert.equal(prepared.windows.proofInclusions, 63);
  assert.equal(prepared.windows.interveningFinalizedDependencies, 62);
  assert.equal(prepared.windows.declaredWorkBudgetSeconds, "420");
  // 120 + 60 + 62 * 15 + 300 + 60.
  assert.equal(prepared.windows.declaredProofBudgetSeconds, "1470");
  assert.equal(prepared.windows.collectionExpiry, null);
  assert.deepEqual(prepared.units, {
    decimals: 6,
    minedLifetime: "291666666602500",
    airdropCeiling: "15350877192982",
    combinedCeiling: "307017543795482",
  });
  const founder = getAddressEncoder().encode(prepared.founder);
  const currency = (await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [seed("native-currency"), founder, Buffer.from(example.identity.slice(2), "hex")] }))[0];
  const genesis = getBase58Encoder().encode(example.genesis);
  // v3 creates a versioned mint PDA: no mint keypair belongs in the profile.
  const mint = (await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [seed("native-mint-v2"), getAddressEncoder().encode(currency), genesis] }))[0];
  const supply = (await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [seed("native-supply"), getAddressEncoder().encode(currency)] }))[0];
  const airdrop = (await getProgramDerivedAddress({ programAddress: TOKEN_GATE,
    seeds: [seed("native-airdrop-v3"), getAddressEncoder().encode(currency)] }))[0];
  assert.deepEqual(
    { currency: prepared.currency, mint: prepared.mint, supply: prepared.supply, airdrop: prepared.airdrop },
    { currency, mint, supply, airdrop },
  );
  assert.equal(prepared.instruction.programAddress, PROGRAM);
  assert.deepEqual(prepared.instruction.accounts, [
    { address: prepared.founder, role: AccountRole.WRITABLE_SIGNER },
    { address: currency, role: AccountRole.WRITABLE },
    { address: mint, role: AccountRole.WRITABLE },
    { address: supply, role: AccountRole.WRITABLE },
    { address: airdrop, role: AccountRole.WRITABLE },
    { address: TOKEN_GATE, role: AccountRole.READONLY },
    { address: example.tokenProgram, role: AccountRole.READONLY },
    { address: "11111111111111111111111111111111", role: AccountRole.READONLY },
    { address: PROGRAM, role: AccountRole.READONLY },
  ]);
  const decoded: unknown = coder.decode(
    Buffer.from(prepared.instruction.dataBase64, "base64"),
  );
  assert.ok(object(decoded) && object(decoded.data) && object(decoded.data.parameters));
  assert.equal(decoded.name, "create_currency_v3");
  assert.equal(decoded.data.parameters.epoch_budget, 41666666666n);
  assert.equal(decoded.data.parameters.work_window, 3600n);
  assert.equal(decoded.data.parameters.proof_window, 7200n);
  assert.equal(decoded.data.parameters.airdrop_ceiling, 15350877192982n);
  assert.deepEqual(decoded.data.parameters.identity, new Array<number>(32).fill(0x2a));
  assert.deepEqual(decoded.data.airdrop_root, new Array<number>(32).fill(0x5a));
  const { sha256, ...body } = prepared;
  assert.equal(sha256, createHash("sha256").update(JSON.stringify(body)).digest("hex"));
  assert.ok(!("signatures" in prepared));
});

test("different independent configuration changes native domain, ABI and supply without claiming shared supply", async () => {
  const a = await prepareNativeDeployment(example);
  const b = await prepareNativeDeployment({
    ...example,
    identity: "0x" + "43".repeat(32),
    name: "Copper",
    symbol: "COP",
    tokenProgram: "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
    epochBudget: "9",
    eraLength: "3",
    airdropCeiling: "7",
  });
  for (const key of ["currency", "mint", "supply", "airdrop", "sha256"] as const)
    assert.notEqual(a[key], b[key]);
  assert.notEqual(a.instruction.dataBase64, b.instruction.dataBase64);
  // 9+4+2+1 per era over three eras, plus the reserved airdrop ceiling.
  assert.equal(b.units.combinedCeiling, "55");
  assert.equal(b.mode, "independent-native");
  assert.equal(b.windows.liveQualification, "UNQUALIFIED");
});

test("profile rejects rounded/ambiguous integers, unsafe native domain, stale v2 fields and unsupported shared mode", async () => {
  for (const bad of [1, 1.5, true, "01", "1.0", "1e3", "-1", " 1", (1n << 64n).toString()])
    await assert.rejects(prepareNativeDeployment({ ...example, epochBudget: bad }));
  for (const mutation of [
    { mode: "shared" },
    { globalSupply: true },
    { format: "future-unknown" },
    // v3 derives the mint PDA; a supplied mint key is a stale v2 profile.
    { mint: "52YNWXcsD5vfg89jjhKZDQVv66NgaRWdQKumuefpGYLh" },
    { decimals: "20" },
    { epochBudget: "0" },
    { workWindow: "0" },
    { eraLength: "0" },
    { squarings: (1n << 63n).toString() },
    { earliestStart: ((1n << 63n) - 1n).toString() },
    { epochBudget: (1n << 63n).toString(), eraLength: "1", airdropCeiling: "1" },
    { modulus: "0x" + "ff".repeat(255) + "fe" },
    { identity: "0x" + "aa".repeat(31) },
    { airdropRoot: "0x" + "AA".repeat(32) },
    { airdropRoot: undefined },
    { airdropRoot: "0x" + "00".repeat(32) },
    { name: "x".repeat(65) },
    { name: "" },
    { symbol: "aa\0bb" },
    { founder: "11111111111111111111111111111111" },
    { tokenProgram: "11111111111111111111111111111111" },
  ])
    await assert.rejects(prepareNativeDeployment({ ...example, ...mutation }), JSON.stringify(mutation));
  // With nothing reserved, an all-zero root is a valid "no airdrop" deployment.
  const none = await prepareNativeDeployment({ ...example, airdropCeiling: "0", airdropRoot: "0x" + "00".repeat(32) });
  assert.equal(none.units.airdropCeiling, "0");
});

test("toy windows cannot pass declared finalized scheduling budget and larger numbers never grant qualification", async () => {
  await assert.rejects(
    prepareNativeDeployment({ ...example, workWindow: "10", proofWindow: "14" }),
    /62 finalized dependencies/,
  );
  await assert.rejects(
    prepareNativeDeployment({ ...example, windowBudget: { ...example.windowBudget, finalizedStepSeconds: "0" } }),
    /must be positive/,
  );
  const exact = await prepareNativeDeployment({ ...example, workWindow: "421", proofWindow: "1471" });
  assert.equal(exact.windows.liveQualification, "UNQUALIFIED");
  assert.ok(exact.remainingAdmission.some((x) => x.includes("live work/proof")));
  await assert.rejects(
    prepareNativeDeployment({ ...example, proofWindow: "1470" }),
    /must exceed declared design budgets/,
  );
  await assert.rejects(
    prepareNativeDeployment({ ...example, workWindow: "420" }),
    /must exceed declared design budgets/,
  );
});

test("artifact carries the deployment admission pins for the currency the program will create", async () => {
  const prepared = await prepareNativeDeployment(example);
  const [, bump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [seed("native-currency"), getAddressEncoder().encode(prepared.founder), Buffer.from(example.identity.slice(2), "hex")] });
  const padded = (text: string, size: number) => {
    const bytes = new Array<number>(size).fill(0);
    bytes.splice(0, text.length, ...new TextEncoder().encode(text));
    return bytes;
  };
  // Expected stored state from the program's create_currency_v2 field assignment, in IDL order.
  const created = {
    founder: address(example.founder), identity: new Array<number>(32).fill(0x2a),
    genesis: Array.from(getBase58Encoder().encode(example.genesis)), mint: prepared.mint, supply: prepared.supply,
    name: padded("Example local planning", 64), symbol: padded("EXMPL", 16),
    modulus: Array.from(Buffer.from(example.modulus.slice(2), "hex")),
    epochBudget: 41666666666n, eraLength: 3500n, squarings: 1000n, workWindow: 3600n, proofWindow: 7200n,
    earliestStart: 0n, airdropCeiling: 15350877192982n, minedLifetime: 291666666602500n,
    minedTotal: 0n, latestEpoch: 0n, seededCount: 0n, lastSeededEpoch: 0n,
    bump, decimals: 6, padding: new Array<number>(6).fill(0),
  } as Parameters<typeof nativeDeploymentCurrencyHashV1>[0];
  assert.deepEqual(prepared.admission, {
    version: 1,
    genesis: example.genesis,
    currency: prepared.currency,
    mint: prepared.mint,
    tokenProgram: example.tokenProgram,
    decimals: 6,
    immutableCurrencySha256: nativeDeploymentCurrencyHashV1(created),
  });
  // Program executable pins come from separately trusted artifacts, never from a profile.
  assert.ok(!("programs" in prepared.admission));
});

test("prepare:deployment command prints the unsigned artifact and refuses a bad profile", async () => {
  const run = (...args: Array<string>) => spawnSync(process.execPath, ["--import", "tsx", "tools/prepare-deployment.ts", ...args],
    { encoding: "utf8" });
  const ok = run("configs/example-local-profile.json");
  assert.equal(ok.status, 0, ok.stderr);
  assert.deepEqual(JSON.parse(ok.stdout), JSON.parse(JSON.stringify(await prepareNativeDeployment(example))));
  const usage = run();
  assert.equal(usage.status, 1);
  assert.match(usage.stderr, /Usage: npm run prepare:deployment/);
  const bad = run("package.json");
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /Unsupported profile field/);
  assert.equal(bad.stdout, "");
});

test("the named PRRP and Copper profiles each prepare an independent unsigned deployment", async () => {
  const run = (profile: string) => spawnSync(process.execPath, ["--import", "tsx", "tools/prepare-deployment.ts", profile],
    { encoding: "utf8" });
  const prepared: Record<string, Awaited<ReturnType<typeof prepareNativeDeployment>>> = {};
  for (const name of ["prrp-local", "copper-local"]) {
    const printed = run(`configs/${name}.json`);
    assert.equal(printed.status, 0, `${name}: ${printed.stderr}`);
    prepared[name] = JSON.parse(printed.stdout);
    assert.equal(prepared[name].mode, "independent-native");
    assert.equal(prepared[name].windows.liveQualification, "UNQUALIFIED");
  }
  const prrp = prepared["prrp-local"];
  const copper = prepared["copper-local"];
  // PRRP's schedule at six decimals: B = 41,666.666666 a window, H = 3,500 windows an era.
  assert.deepEqual(prrp.units, { decimals: 6, minedLifetime: "291666666602500", airdropCeiling: "15350877192982",
    combinedCeiling: "307017543795482" });
  // Copper's: B = 1,234.567890 a window, H = 17 (lifetime from perp_reference.schedule.lifetime_mined).
  assert.deepEqual(copper.units, { decimals: 6, minedLifetime: "41975308056", airdropCeiling: "2000000000",
    combinedCeiling: "43975308056" });
  for (const key of ["currency", "mint", "supply", "airdrop", "sha256"] as const)
    assert.notEqual(prrp[key], copper[key], key);
  const parameters = (dataBase64: string) => {
    const decoded: unknown = coder.decode(Buffer.from(dataBase64, "base64"));
    assert.ok(object(decoded) && object(decoded.data) && object(decoded.data.parameters));
    return decoded.data.parameters;
  };
  const text = (bytes: unknown) => new TextDecoder().decode(Uint8Array.from(bytes as Array<number>)).replace(/\0+$/, "");
  assert.deepEqual([text(parameters(prrp.instruction.dataBase64).name), text(parameters(prrp.instruction.dataBase64).symbol)],
    ["PRRP", "PRRP"]);
  assert.deepEqual([text(parameters(copper.instruction.dataBase64).name), text(parameters(copper.instruction.dataBase64).symbol)],
    ["Copper Mining", "COPR"]);
});

test("a currency created after its profile's earliest start is admitted with the anchored start, and nothing else", async () => {
  const prepared = await prepareNativeDeployment(example);
  assert.equal(prepared.windows.earliestStart, "0");
  const [, bump] = await getProgramDerivedAddress({ programAddress: PROGRAM,
    seeds: [seed("native-currency"), getAddressEncoder().encode(prepared.founder), Buffer.from(example.identity.slice(2), "hex")] });
  const padded = (text: string, size: number) => {
    const bytes = new Array<number>(size).fill(0);
    bytes.splice(0, text.length, ...new TextEncoder().encode(text));
    return bytes;
  };
  const predicted = {
    founder: address(example.founder), identity: new Array<number>(32).fill(0x2a),
    genesis: Array.from(getBase58Encoder().encode(example.genesis)), mint: prepared.mint, supply: prepared.supply,
    name: padded("Example local planning", 64), symbol: padded("EXMPL", 16),
    modulus: Array.from(Buffer.from(example.modulus.slice(2), "hex")),
    epochBudget: 41666666666n, eraLength: 3500n, squarings: 1000n, workWindow: 3600n, proofWindow: 7200n,
    earliestStart: 0n, airdropCeiling: 15350877192982n, minedLifetime: 291666666602500n,
    minedTotal: 0n, latestEpoch: 0n, seededCount: 0n, lastSeededEpoch: 0n,
    bump, decimals: 6, padding: new Array<number>(6).fill(0),
  } as Parameters<typeof nativeDeploymentCurrencyHashV1>[0];
  // Created exactly as predicted: the prepared pin stands.
  assert.equal(createdCurrencyAdmissionV1(prepared, predicted), prepared.admission.immutableCurrencySha256);
  // create_currency anchored the earliest start at its own clock (G-1): the pin is the chain's.
  const anchored = { ...predicted, earliestStart: 1_790_000_000n };
  assert.equal(createdCurrencyAdmissionV1(prepared, anchored), nativeDeploymentCurrencyHashV1(anchored));
  // Any other difference, or a start earlier than the profile's, is another currency.
  assert.throws(() => createdCurrencyAdmissionV1(prepared, { ...anchored, epochBudget: 1n }), /not the prepared currency/);
  const later = await prepareNativeDeployment({ ...example, earliestStart: "1800000000" });
  assert.throws(() => createdCurrencyAdmissionV1(later, { ...predicted, earliestStart: 1_790_000_000n }), /not the prepared currency/);
});

// Supplied-data and mocked account-observation controls; no loader/SVM admission claim.
import test from "node:test";
import assert from "node:assert/strict";
import { PROGRAM, TOKEN_GATE, validateNativeStartupDataV1, admitNativeDeploymentV1, nativeDeploymentCurrencyHashV1,
  NativeAdmittedDeploymentV1,
  NativeMiningClient, stepNativeMiningV1, stepNativeEpochV1, type NativeDeploymentAdmissionV1, type NativeExecutablePinV1 } from "../client/native-client.js";
const tokenPrograms = ["TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"];
function offered(tokenProgram: string) {
  const manifest = { version: 1, mode: "independent-native", genesis: PROGRAM,
    miningProgram: PROGRAM, tokenGateProgram: TOKEN_GATE,
    currency: "SysvarC1ock11111111111111111111111111111111", mint: tokenProgram,
    tokenProgram, payer: PROGRAM, signer: PROGRAM, recipient: TOKEN_GATE,
    miningProgramCodeSha256: "0x" + "ab".repeat(32), tokenGateCodeSha256: "0x" + "cd".repeat(32),
    decimals: 6, epochBudget: "5", squarings: "1000", primalityRounds: "64",
    workWindow: "10", proofWindow: "14", maximumTransactionFee: "10", maximumLifecycleFee: "30" };
  const { version, mode, maximumTransactionFee, maximumLifecycleFee, ...domain } = manifest;
  const observations = { ...domain, financials: { balance: "50", refundableRent: "10", reserve: "10",
    transactionFee: "5", lifecycleFee: "30" }, directory: { exists: true, isDirectory: true,
      absolute: true, ownerMatches: true, symlink: false, mode: 0o700 } };
  return { manifest, observations };
}
function check(manifest: unknown, observations: unknown, code?: string) {
  const before = JSON.stringify([manifest, observations]);
  const outcome = validateNativeStartupDataV1(manifest, observations);
  assert.equal(JSON.stringify([manifest, observations]), before);
  assert.equal(outcome.ready_to_mine, false);
  assert.equal(outcome.runtime_admission, "pending");
  assert.equal(outcome.supplied_data, code ? "refused" : "consistent");
  assert.deepEqual(outcome.refusals, code ? [code] : []);
  assert.equal(outcome.pending_checks.length, 5);
  assert.ok(!JSON.stringify(outcome).includes("sensitive-secret"));
}
test("both token programs accept only supplied consistency and never mining readiness", () => {
  for (const token of tokenPrograms) {
    const { manifest, observations } = offered(token); check(manifest, observations);
  }
});
test("every native domain/units/account/code observation is bound", () => {
  for (const key of ["genesis", "miningProgram", "tokenGateProgram", "currency", "mint", "tokenProgram",
      "payer", "signer", "recipient", "miningProgramCodeSha256", "tokenGateCodeSha256", "decimals",
      "epochBudget", "squarings", "primalityRounds", "workWindow", "proofWindow"]) {
    const { manifest, observations } = offered(tokenPrograms[0]);
    check(manifest, { ...observations, [key]: "sensitive-secret" }, "invalid_observations");
  }
});
test("strict JSON rejects absent fields, shared mode, bad identity/units and unknown secrets", () => {
  for (const delta of [{ version: true }, { mode: "shared" }, { decimals: 20 }, { decimals: 1.5 },
      { epochBudget: "18446744073709551616" }, { epochBudget: 5 }, { epochBudget: "01" },
      { epochBudget: "0" }, { workWindow: "9223372036854775807" }, { squarings: "9223372036854775808" }, { primalityRounds: "63" },
      { signer: TOKEN_GATE }, { recipient: "11111111111111111111111111111111" },
      { miningProgramCodeSha256: "0xabc" }, { privateKey: "sensitive-secret" }]) {
    const { manifest, observations } = offered(tokenPrograms[0]);
    check({ ...manifest, ...delta }, observations, "invalid_manifest");
  }
  const { manifest, observations } = offered(tokenPrograms[0]);
  const { genesis, ...incomplete } = manifest; check(incomplete, observations, "invalid_manifest");
  check({ ...manifest, miningProgram: TOKEN_GATE }, observations, "unsupported_client_programs");
});
test("integer fee caps, refundable rent, reserve, overflow and private metadata stay separate", () => {
  for (const [key, value, code] of [["balance", "49", "insufficient_supplied_balance"],
      ["transactionFee", "11", "fee_cap_exceeded"], ["lifecycleFee", "31", "fee_cap_exceeded"],
      ["reserve", "18446744073709551615", "invalid_financials"],
      ["balance", true, "invalid_financials"], ["refundableRent", "01", "invalid_financials"]]) {
    const { manifest, observations } = offered(tokenPrograms[0]);
    check(manifest, { ...observations, financials: { ...observations.financials, [String(key)]: value } }, String(code));
  }
  for (const delta of [{ mode: 0o755 }, { symlink: true }, { ownerMatches: false }, { exists: false },
      { absolute: 1 }, { isDirectory: false }]) {
    const { manifest, observations } = offered(tokenPrograms[0]);
    check(manifest, { ...observations, directory: { ...observations.directory, ...delta } }, "unsafe_supplied_directory");
  }
});


// Mocked-observation controls, not loader/SVM/runtime admission evidence.
import { mkdtemp, rm, lstat, writeFile, readFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { type IdlAccounts } from "@anchor-lang/core";
import { address, createNoopSigner } from "@solana/kit";
import { getMintEncoder } from "@solana-program/token";
import type { Solana } from "../idl/coremine.js";
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { admissionFixture, admissionHash, addressBytes } from "./admission-fixture.js";

test("deployment admission observes pinned finalized legacy/upgradeable code and both mint programs", async () => {
  for (const token of tokenPrograms) for (const upgradeable of [false, true]) {
    const fixture = await admissionFixture(address(token), upgradeable);
    const result = await admitNativeDeploymentV1(fixture.options, 64n);
    assert.deepEqual(result, { minimumContextSlot: 64n, ready_to_mine: false });
    // The primary transport is boundary endpoint "a": two endpoints, one snapshot each.
    assert.equal(fixture.requests.filter(method => method === "getMultipleAccounts").length, 2);
    assert.ok(fixture.requests.every(method => ["getGenesisHash", "getMultipleAccounts"].includes(method)));
  }
});

test("deployment admission refuses missing, stale, mismatched code, loader, native state and mint authority", async () => {
  type Fixture = Awaited<ReturnType<typeof admissionFixture>>;
  const defects: Array<(fixture: Fixture) => void> = [
    f => f.bank.delete(PROGRAM),
    f => f.pins.programs.mining.accountSha256 = `0x${"00".repeat(32)}`,
    f => f.pins.programs.mining.codeSha256 = `0x${"00".repeat(32)}`,
    f => f.pins.programs.mining.owner = PROGRAM,
    f => f.bank.set(PROGRAM, { ...f.bank.get(PROGRAM)!, executable: false }),
    f => f.bank.set(f.currency, { ...f.bank.get(f.currency)!, owner: TOKEN_GATE }),
    f => f.bank.set(f.supply, { ...f.bank.get(f.supply)!, owner: PROGRAM }),
    f => f.bank.set(f.mint, { ...f.bank.get(f.mint)!, owner: PROGRAM }),
    f => f.setAccount(f.mint, f.pins.tokenProgram, false, new Uint8Array(83)),
    f => f.setAccount(f.currency, PROGRAM, false, new Uint8Array(f.program.account.nativeCurrency.size)),
    f => f.pins.immutableCurrencySha256 = `0x${"00".repeat(32)}`,
    f => f.pins.decimals = 7,
    f => f.pins.programs.mining.programData!.upgradeAuthority = PROGRAM,
    f => f.pins.programs.mining.programData!.accountSha256 = `0x${"00".repeat(32)}`,
    f => f.bank.delete(f.pins.programs.mining.programData!.address),
    f => {
      const replaced = new Uint8Array(36); replaced[0] = 2; replaced.set(addressBytes(f.mint), 4);
      f.setAccount(PROGRAM, f.pins.programs.mining.owner, true, replaced);
      f.pins.programs.mining.accountSha256 = admissionHash(replaced);
    },
    f => f.setAccount(f.mint, f.pins.tokenProgram, false, new Uint8Array(getMintEncoder().encode({
      mintAuthority: PROGRAM, supply: 0n, decimals: 6, isInitialized: true, freezeAuthority: null }))),
    f => f.setAccount(f.mint, f.pins.tokenProgram, false, new Uint8Array(getMintEncoder().encode({
      mintAuthority: f.supply, supply: 0n, decimals: 6, isInitialized: true, freezeAuthority: PROGRAM }))),
    f => f.stale(), f => f.disagree(), f => f.differing(), f => f.wrongGenesis(),
  ];
  for (const token of tokenPrograms) for (const defect of defects) {
    const fixture = await admissionFixture(address(token), true); defect(fixture);
    await assert.rejects(admitNativeDeploymentV1(fixture.options, 64n));
    assert.ok(!fixture.requests.includes("sendTransaction"));
  }
});

test("deployment admission rereads until both providers' snapshots share one finalized slot", async () => {
  // The finalized slot moves after each of the first four snapshots: 64, 65 then 66, 67
  // disagree on the slot; the third round agrees on slot 68 with identical accounts.
  const fixture = await admissionFixture(address(tokenPrograms[0]), true);
  fixture.moving(4);
  assert.deepEqual(await admitNativeDeploymentV1(fixture.options, 64n), { minimumContextSlot: 68n, ready_to_mine: false });
  assert.equal(fixture.requests.filter(method => method === "getMultipleAccounts").length, 6);
});

test("deployment admission copies pins before asynchronous reads and binds new journals without relabeling", async () => {
  const fixture = await admissionFixture(address(tokenPrograms[0]), true);
  fixture.mutatePins(() => { fixture.pins.programs.mining.codeSha256 = `0x${"00".repeat(32)}`; });
  assert.equal((await admitNativeDeploymentV1(fixture.options)).minimumContextSlot, 64n);
  await assert.rejects(admitNativeDeploymentV1(fixture.options));
  const good = await admissionFixture(address(tokenPrograms[0]), false);
  const directory = await mkdtemp(join(tmpdir(), "coremine-admission-journal-"));
  try {
    const options = { ...good.options, signer: createNoopSigner(PROGRAM), recipient: TOKEN_GATE,
      directory, minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n };
    const legacy = await NativeMiningClient.open({ ...options, deploymentAdmission: undefined });
    const checkpoint: unknown = Reflect.get(legacy, "checkpoint");
    assert.ok(checkpoint && typeof checkpoint === "object" && "binding" in checkpoint);
    // Opaque unit journal markers, not a claimed valid signed transaction.
    const retained = { ...checkpoint, pending: { action: "commit", signature: "opaque-unit-signature",
      wireBase64: "AA==", lastValidBlockHeight: "100" } };
    await writeFile(join(directory, "journey.json"), JSON.stringify(retained), { mode: 0o600 });
    const before = await readFile(join(directory, "journey.json"), "utf8");
    await assert.rejects(NativeMiningClient.open(options), /binding differs/);
    assert.equal(await readFile(join(directory, "journey.json"), "utf8"), before);
    assert.ok(!good.requests.includes("sendTransaction"));
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("invalid deployment refuses all finite entrypoints before journal, work or signer use", async () => {
  for (const token of tokenPrograms) for (const defect of ["code", "owner", "mint-layout", "disagreement"] as const) {
    const fixture = await admissionFixture(address(token), true);
    if (defect === "code") fixture.pins.programs.gate.codeSha256 = `0x${"00".repeat(32)}`;
    if (defect === "owner") fixture.bank.set(fixture.currency, { ...fixture.bank.get(fixture.currency)!, owner: TOKEN_GATE });
    if (defect === "mint-layout") fixture.setAccount(fixture.mint, fixture.pins.tokenProgram, false, new Uint8Array(83));
    if (defect === "disagreement") fixture.disagree();
    const refusal = /Deployment admission/;
    const root = await mkdtemp(join(tmpdir(), "coremine-admission-before-work-"));
    let signatures = 0;
    const signer = { ...createNoopSigner(PROGRAM), signTransactions: async () => {
      signatures += 1; throw new Error("No transaction signature before deployment admission");
    }, signMessages: async () => { signatures += 1; throw new Error("No consent signature before deployment admission"); } };
    try {
      const options = { ...fixture.options, signer, recipient: TOKEN_GATE, directory: join(root, "journey"),
        minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n,
        miningBudget: { maximumFeeLamports: 10000n, maximumRentLamports: 10000000n, reserveLamports: 1n } };
      await assert.rejects(NativeMiningClient.open(options), refusal);
      const { epoch, ...cold } = options; assert.ok(epoch);
      await assert.rejects(stepNativeMiningV1({ ...cold, expectedGenesis: PROGRAM }), refusal);
      await assert.rejects(stepNativeEpochV1({ ...options, expectedGenesis: PROGRAM,
        maximumTransactionFeeLamports: 10000n, maximumEpochRentLamports: 10000000n, balanceReserveLamports: 1n }), refusal);
      assert.equal(signatures, 0); assert.ok(!fixture.requests.includes("sendTransaction"));
      assert.ok(!fixture.requests.includes("simulateTransaction"));
      await assert.rejects(lstat(options.directory), { code: "ENOENT" });
    } finally { await rm(root, { recursive: true, force: true }); }
  }
});


test("admitted work consumes verified snapshot and refuses later substituted immutable work bytes", async () => {
  for (const token of tokenPrograms) for (const field of ["currency", "epoch"] as const) {
    const fixture = await admissionFixture(address(token), true);
    const key = fixture[field], account = fixture.bank.get(key)!;
    const altered = field === "currency"
      ? fixture.program.coder.accounts.decode<IdlAccounts<Solana>["nativeCurrency"]>("nativeCurrency", Buffer.from(account.data[0], "base64"))
      : fixture.program.coder.accounts.decode<IdlAccounts<Solana>["nativeEpoch"]>("nativeEpoch", Buffer.from(account.data[0], "base64"));
    if ("modulus" in altered) altered.modulus = new Array<number>(256).fill(253);
    else altered.seed = new Array<number>(32).fill(3);
    const changed = new Uint8Array(await fixture.program.coder.accounts.encode(field === "currency" ? "nativeCurrency" : "nativeEpoch", altered));
    fixture.singleReadOverrides.set(key, { ...account, data: [Buffer.from(changed).toString("base64"), "base64"] });
    const directory = await mkdtemp(join(tmpdir(), "coremine-admitted-domain-"));
    let signatures = 0;
    const signer = { ...createNoopSigner(PROGRAM), signTransactions: async () => {
      signatures += 1; throw new Error("No signature for substituted work domain");
    } };
    try {
      const client = await NativeMiningClient.open({ ...fixture.options, signer, recipient: TOKEN_GATE,
        directory, minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n,
        miningBudget: { maximumFeeLamports: 10000n, maximumRentLamports: 10000000n, reserveLamports: 1n } });
      // open uses the agreeing batch; the inconsistent subsequent account read is refused.
      await assert.rejects(client.tick(), /Deployment admission subsequent .* configuration differs/);
      assert.equal(signatures, 0); assert.ok(!fixture.requests.includes("sendTransaction"));
      await assert.rejects(lstat(join(directory, "values")), { code: "ENOENT" });
    } finally { await rm(directory, { recursive: true, force: true }); }
  }
});


// Regression seams: public open/tick and admission over mocked account observations.
for (const token of tokenPrograms) {
  test(`opened epoch anchor refuses matching refreshed batch and single seed substitution: ${token}`, async () => {
    const fixture = await admissionFixture(address(token), true);
    const directory = await mkdtemp(join(tmpdir(), "coremine-epoch-anchor-"));
    let signatures = 0;
    const signer = { ...createNoopSigner(PROGRAM), signTransactions: async () => {
      signatures += 1; throw new Error("No signature before immutable epoch refusal");
    } };
    try {
      // Every tick re-admits (interval 0), so both the finalized batch and the snapshot are checked.
      const client = await NativeMiningClient.open({ ...fixture.options, signer, recipient: TOKEN_GATE,
        deployment: NativeAdmittedDeploymentV1.create({ ...fixture.options, readmitIntervalMs: 0 }),
        directory, minerExecutable: "/not-invoked", maximumPriorityMicroLamports: 0n });
      // Stop the first unchanged-S1 tick before any possible native work. This
      // retains the actual public client's bound journal, not a recreated binding.
      // The fixture withholds the Clock: the tick stops at its snapshot, before native work.
      await assert.rejects(client.tick(), /Native Clock sysvar is unavailable/);
      const journalFile = join(directory, "journey.json");
      const initial: unknown = JSON.parse(await readFile(journalFile, "utf8"));
      assert.ok(initial && typeof initial === "object" && "binding" in initial && typeof initial.binding === "string");
      // Opaque unit pending fields; no signature/wire validity is claimed here.
      await writeFile(journalFile, JSON.stringify({ ...initial, pending: { action: "commit",
        signature: "retained-unit-signature", wireBase64: "AA==", lastValidBlockHeight: "100" } }), { mode: 0o600 });
      const before = await readFile(journalFile, "utf8");
      const original = fixture.bank.get(fixture.epoch)!;
      const changed = fixture.program.coder.accounts.decode<IdlAccounts<Solana>["nativeEpoch"]>("nativeEpoch", Buffer.from(original.data[0], "base64"));
      changed.seed = new Array<number>(32).fill(2);
      const encoded = new Uint8Array(await fixture.program.coder.accounts.encode("nativeEpoch", changed));
      // The finalized batch changes the seed while confirmed reads still show the original.
      fixture.singleReadOverrides.set(fixture.epoch, original);
      fixture.setAccount(fixture.epoch, PROGRAM, false, encoded);
      let snapshotCount = fixture.requests.filter(method => method === "getMultipleAccounts").length;
      await assert.rejects(client.tick(), /Deployment admission opened immutable epoch anchor differs/);
      assert.equal(fixture.requests.filter(method => method === "getMultipleAccounts").length, snapshotCount + 2);
      // A single confirmed read substitutes the seed under an unchanged finalized batch.
      fixture.setAccount(fixture.epoch, PROGRAM, false, Buffer.from(original.data[0], "base64"));
      fixture.singleReadOverrides.set(fixture.epoch, { ...original, data: [Buffer.from(encoded).toString("base64"), "base64"] });
      snapshotCount = fixture.requests.filter(method => method === "getMultipleAccounts").length;
      await assert.rejects(client.tick(), /Deployment admission subsequent epoch configuration differs/);
      assert.equal(fixture.requests.filter(method => method === "getMultipleAccounts").length, snapshotCount + 3);
      assert.equal(await readFile(journalFile, "utf8"), before, "refused refresh cannot mutate or rebind the original journal/pending marker");
      assert.equal(signatures, 0); assert.ok(!fixture.requests.includes("sendTransaction"));
      assert.ok(!fixture.requests.includes("getSignatureStatuses"));
      await assert.rejects(lstat(join(directory, "values")), { code: "ENOENT" });
    } finally { await rm(directory, { recursive: true, force: true }); }
  });

  test(`admission accepts holder burns while cumulative issuance and outstanding caps remain bound: ${token}`, async () => {
    const fixture = await admissionFixture(address(token), true);
    const currency = fixture.program.coder.accounts.decode<IdlAccounts<Solana>["nativeCurrency"]>("nativeCurrency",
      Buffer.from(fixture.bank.get(fixture.currency)!.data[0], "base64"));
    const supply = fixture.gate.coder.accounts.decode<IdlAccounts<CoremineTokenGate>["nativeSupply"]>("nativeSupply",
      Buffer.from(fixture.bank.get(fixture.supply)!.data[0], "base64"));
    currency.minedTotal = 5n; supply.minedTotal = 5n;
    fixture.setAccount(fixture.currency, PROGRAM, false, new Uint8Array(await fixture.program.coder.accounts.encode("nativeCurrency", currency)));
    fixture.setAccount(fixture.supply, TOKEN_GATE, false, new Uint8Array(await fixture.gate.coder.accounts.encode("nativeSupply", supply)));
    const mint = (outstanding: bigint) => fixture.setAccount(fixture.mint, address(token), false,
      new Uint8Array(getMintEncoder().encode({ mintAuthority: fixture.supply, supply: outstanding,
        decimals: 6, isInitialized: true, freezeAuthority: null })));
    mint(4n);
    assert.deepEqual(await admitNativeDeploymentV1(fixture.options, 64n), { minimumContextSlot: 64n, ready_to_mine: false });
    mint(0n);
    assert.equal((await admitNativeDeploymentV1(fixture.options, 64n)).ready_to_mine, false);
    mint(6n);
    await assert.rejects(admitNativeDeploymentV1(fixture.options, 64n), /mint authority\/units\/supply differs/);
    mint(4n); supply.minedTotal = 4n;
    fixture.setAccount(fixture.supply, TOKEN_GATE, false, new Uint8Array(await fixture.gate.coder.accounts.encode("nativeSupply", supply)));
    await assert.rejects(admitNativeDeploymentV1(fixture.options, 64n), /Gate schedule\/binding differs/);
    assert.ok(fixture.requests.every(method => ["getGenesisHash", "getMultipleAccounts"].includes(method)));
  });
}

test("deployment admission reads verified program code once per run, then only its unchanged metadata", async () => {
  // Real programs are hundreds of KB; public endpoints rate-limit reading them on every tick.
  // Once a run's admitted deployment has verified the code against the pins, its later reads
  // slice each code account to its metadata and require it unchanged: an upgrade rewrites
  // ProgramData's slot.
  for (const upgradeable of [true, false]) {
    const fixture = await admissionFixture(address(tokenPrograms[0]), upgradeable, upgradeable ? 20_000 : 20_001);
    fixture.honourSlices();
    const run = NativeAdmittedDeploymentV1.create(fixture.options);
    assert.equal((await run.admit(64n)).slot, 64n);
    const first = fixture.accountBytes();
    assert.ok(first > 2 * 4 * 20_000, `the first admission reads all code: ${first}`);
    assert.equal((await run.admit(64n)).slot, 64n);
    const second = fixture.accountBytes() - first;
    assert.ok(second < first / 4, `later admissions read metadata only: ${second} of ${first}`);
    assert.ok(fixture.slices.at(-1) !== undefined, "the later read is sliced");
  }
});

test("deployment admission refuses code changed after it was verified, even when reads are sliced", async () => {
  type Fixture = Awaited<ReturnType<typeof admissionFixture>>;
  const programData = (f: Fixture) => f.pins.programs.mining.programData!.address;
  const changes: Array<[string, (f: Fixture) => void]> = [
    ["an upgrade (new slot and code)", f => {
      const data = Buffer.from(f.bank.get(programData(f))!.data[0], "base64");
      data[4] = 13; data[data.length - 1] = 7;
      f.setAccount(programData(f), f.pins.programs.mining.owner, false, data);
    }],
    ["the authority removed", f => {
      const data = Buffer.from(f.bank.get(programData(f))!.data[0], "base64");
      data[12] = 0;
      f.setAccount(programData(f), f.pins.programs.mining.owner, false, data);
    }],
    ["an extended ProgramData", f => {
      const data = Buffer.from(f.bank.get(programData(f))!.data[0], "base64");
      f.setAccount(programData(f), f.pins.programs.mining.owner, false, Buffer.concat([data, Buffer.alloc(8)]));
    }],
  ];
  // One run's deployment verifies the code, then sees it change while it reads sliced.
  for (const [name, change] of changes) {
    const fixture = await admissionFixture(address(tokenPrograms[0]), true, 30_000);
    fixture.honourSlices();
    const run = NativeAdmittedDeploymentV1.create(fixture.options);
    await run.admit(64n);
    change(fixture);
    await assert.rejects(run.admit(64n), /Deployment admission/, name);
  }
});

// SOURCE ONLY: these pure supplied-data controls are unrun.
import test from "node:test";
import assert from "node:assert/strict";
import { PROGRAM, TOKEN_GATE, validateNativeStartupDataV1 } from "../client/native-client.js";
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

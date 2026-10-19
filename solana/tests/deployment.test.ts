import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { BorshInstructionCoder } from "@anchor-lang/core";
import {
  AccountRole,
  getAddressEncoder,
  getBase58Encoder,
  getProgramDerivedAddress,
} from "@solana/kit";
import example from "../configs/example-local-profile.json" with { type: "json" };
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { prepareNativeDeployment } from "../client/deployment.js";
import { PROGRAM, TOKEN_GATE } from "../client/native-client.js";

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
const seed = (value: string) => new TextEncoder().encode(value);
// The raw IDL coder reports on-wire snake_case names.
const coder = new BorshInstructionCoder(idl as Solana);

test("unsigned v3 profile preserves exact native ABI, PDAs, supply units and finalized dependency budgets", async () => {
  const prepared = await prepareNativeDeployment(example);
  assert.equal(prepared.windows.liveQualification, "UNQUALIFIED");
  assert.equal(prepared.windows.proofInclusions, 96);
  assert.equal(prepared.windows.interveningFinalizedDependencies, 95);
  assert.equal(prepared.windows.declaredWorkBudgetSeconds, "420");
  assert.equal(prepared.windows.declaredProofBudgetSeconds, "1965");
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

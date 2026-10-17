// Source-only acceptance cases. No compiler or test runtime has executed this proposal.
import test from "node:test";
import assert from "node:assert/strict";
import { address, AccountRole, createNoopSigner, getAddressEncoder, getProgramDerivedAddress } from "@solana/kit";
import { airdropLeafV3, airdropRootV3, airdropMinorUnitsV3, airdropMajorToMinorV3,
  deriveNativeAirdropV3, prepareNativeAirdropProofV3, validateAirdropProofCursorV3, buildAirdropRecipientAtaV3,
  type AirdropProofCursorV3, type AirdropDomainV3 } from "../client/airdrop-v3.js";
const domain: AirdropDomainV3 = {
  genesis: new Uint8Array(32).fill(7),
  miningProgram: address("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES"),
  tokenGateProgram: address("3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs"),
  currency: address("SysvarC1ock11111111111111111111111111111111"),
  mint: address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), decimals: 6,
};
const recipient = address("SysvarS1otHashes111111111111111111111111111");
test("native airdrop leaf binds all deployment units and full32-byte identities", () => {
  const original = airdropLeafV3(domain, recipient, 5n);
  for (const changed of [
    { ...domain, genesis: new Uint8Array(32).fill(8) },
    { ...domain, miningProgram: domain.currency },
    { ...domain, tokenGateProgram: domain.currency },
    { ...domain, currency: domain.mint }, { ...domain, mint: domain.currency },
    { ...domain, decimals: 7 },
  ]) assert.notDeepEqual(airdropLeafV3(changed, recipient, 5n), original);
  assert.notDeepEqual(airdropLeafV3(domain, domain.currency, 5n), original);
  assert.notDeepEqual(airdropLeafV3(domain, recipient, 6n), original);
  assert.deepEqual(airdropRootV3(original, 0n, []), original);
  assert.throws(() => airdropRootV3(original, 1n, []));
  assert.throws(() => airdropRootV3(original, 0n, Array(33).fill(original)));
});
test("airdrop integers never silently round or convert deployment decimals", () => {
  assert.equal(airdropMajorToMinorV3("1.000001", 6), 1000001n);
  assert.equal(airdropMinorUnitsV3((1n << 64n) - 1n, 19), (1n << 64n) - 1n);
  for (const invalid of ["1.5", "01", "-1", "1e3", "18446744073709551616"])
    assert.throws(() => airdropMinorUnitsV3(invalid, 6));
  assert.throws(() => airdropMinorUnitsV3(1n, 20));
  assert.throws(() => airdropMajorToMinorV3("0.0000001", 6));
});

test("depth32 source checkpoint resumes exact ordered context and rejects altered cursors", async () => {
  const path = Array.from({ length: 32 }, (_, index) => new Uint8Array(32).fill(index + 1));
  const position = 0xa55a0013n;
  const leaf = airdropLeafV3(domain, recipient, 5n);
  const root = airdropRootV3(leaf, position, path);
  const airdrop = await deriveNativeAirdropV3(domain.currency, domain.tokenGateProgram);
  const plan = await prepareNativeAirdropProofV3(domain, root, airdrop, recipient, recipient, 5n, position, path);
  let cursor: AirdropProofCursorV3 = { authority: recipient, airdrop, recipient,
    currency: domain.currency, mint: domain.mint, genesis: domain.genesis, root,
    node: leaf, transcript: plan.transcript, amount: 5n, position, depth: 32, processed: 0, initialized: 1 };
  for (const processed of [0, 8, 16, 24, 32]) {
    cursor = { ...cursor, processed, node: airdropRootV3(leaf, position & ((1n << BigInt(processed)) - 1n), path.slice(0, processed)) };
    validateAirdropProofCursorV3(plan, cursor);
  }
  for (const changed of [ { ...cursor, amount: 6n }, { ...cursor, position: position ^ 1n },
    { ...cursor, recipient: domain.currency }, { ...cursor, mint: domain.currency },
    { ...cursor, currency: domain.mint }, { ...cursor, genesis: new Uint8Array(32) },
    { ...cursor, root: new Uint8Array(32) }, { ...cursor, depth: 31 }, { ...cursor, processed: 33 },
    { ...cursor, transcript: new Uint8Array(32) }, { ...cursor, node: new Uint8Array(32) } ])
    assert.throws(() => validateAirdropProofCursorV3(plan, changed));
  await assert.rejects(prepareNativeAirdropProofV3(domain, new Uint8Array(32), airdrop, recipient, recipient, 5n, position, path));
});

test("recipient ATA metadata stays readonly for PDA and executable beneficiaries", async () => {
  const associatedTokenProgram=address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
  const systemProgram=address("11111111111111111111111111111111");
  // No-op signer is only a public metadata fixture here; handler tests use real
  // disposable signatures and program execution, never a signature bypass.
  const payer=createNoopSigner(recipient);
  const encoder=getAddressEncoder();
  const airdrop=await deriveNativeAirdropV3(domain.currency,domain.tokenGateProgram);
  for (const tokenProgram of [address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"),
    address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb")]) {
    for (const owner of [airdrop,domain.currency,domain.mint,domain.miningProgram,
      domain.tokenGateProgram,tokenProgram,associatedTokenProgram,systemProgram,recipient]) {
      const destination=(await getProgramDerivedAddress({programAddress:associatedTokenProgram,
        seeds:[encoder.encode(owner),encoder.encode(tokenProgram),encoder.encode(domain.mint)]}))[0];
      const instruction=buildAirdropRecipientAtaV3(payer,{payer:payer.address,destination,
        recipient:owner,mint:domain.mint,tokenProgram,associatedTokenProgram,systemProgram});
      assert.equal(instruction.accounts[2].address,owner);
      assert.equal(instruction.accounts[2].role,AccountRole.READONLY);
      assert.equal(instruction.accounts[1].address,destination);
      assert.deepEqual(instruction.data,new Uint8Array([1]));
    }
  }
});

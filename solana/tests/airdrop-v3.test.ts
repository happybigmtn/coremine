// Source-only acceptance cases. No compiler or test runtime has executed this proposal.
import test from "node:test";
import assert from "node:assert/strict";
import { address } from "@solana/kit";
import { airdropLeafV3, airdropRootV3, airdropMinorUnitsV3, airdropMajorToMinorV3,
  type AirdropDomainV3 } from "../client/airdrop-v3.js";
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

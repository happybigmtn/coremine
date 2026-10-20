// Executable pins of a network deployment: rebuilt from the local build, and equal to the
// account bytes the chain holds for exactly that build.
import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { address, getAddressEncoder, getProgramDerivedAddress, type Address } from "@solana/kit";
import { deployedProgramPin, upgradeablePin, UPGRADEABLE_LOADER } from "../client/network-deployment.js";

const PROGRAM = address("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");
const AUTHORITY = address("F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ");
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
const code = Uint8Array.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 3, 4, 5]);

/** A chain holding `program` as loader-v3 accounts with the given ProgramData bytes. */
async function chain(programData: Uint8Array) {
  const [dataAddress] = await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER,
    seeds: [getAddressEncoder().encode(PROGRAM)] });
  const program = new Uint8Array(36);
  program[0] = 2;
  program.set(getAddressEncoder().encode(dataAddress), 4);
  const accounts = new Map<Address, { bytes: Uint8Array; executable: boolean }>([
    [PROGRAM, { bytes: program, executable: true }], [dataAddress, { bytes: programData, executable: false }]]);
  const rpc = { getAccountInfo: (key: Address) => ({ send: async () => {
    const account = accounts.get(key);
    return { value: account ? { owner: UPGRADEABLE_LOADER, executable: account.executable,
      data: [Buffer.from(account.bytes).toString("base64"), "base64"] } : null };
  } }) };
  return { rpc: rpc as never, program, dataAddress };
}

/** ProgramData bytes as loader v3 writes them: kind 3, slot, Some(authority) or None, code. */
function programData(slot: number, authority: Address | null, body: Uint8Array) {
  const head = [3, 0, 0, 0, slot & 0xff, (slot >> 8) & 0xff, (slot >> 16) & 0xff, (slot >> 24) & 0xff, 0, 0, 0, 0,
    authority ? 1 : 0, ...(authority ? getAddressEncoder().encode(authority) : new Uint8Array(32))];
  return Uint8Array.from([...head, ...body]);
}

test("a deployed program's pin hashes exactly the accounts the chain holds for the local build", async () => {
  const padded = Uint8Array.from([...code, 0, 0, 0]); // deployed with a max length three bytes longer
  const bytes = programData(0x01020304, AUTHORITY, padded);
  const { rpc, program, dataAddress } = await chain(bytes);
  const pin = await deployedProgramPin(rpc, PROGRAM, code, AUTHORITY);
  assert.equal(pin.deployedSlot, 0x01020304n);
  assert.equal(pin.owner, UPGRADEABLE_LOADER);
  assert.equal(pin.accountSha256, sha256(program));
  assert.equal(pin.codeSha256, sha256(padded));
  assert.deepEqual(pin.programData, { address: dataAddress, accountSha256: sha256(bytes), upgradeAuthority: AUTHORITY });
});

test("a final program's pin carries no upgrade authority", async () => {
  const bytes = programData(77, null, code);
  const { rpc } = await chain(bytes);
  const pin = await deployedProgramPin(rpc, PROGRAM, code, null);
  assert.equal(pin.programData?.upgradeAuthority, null);
  assert.equal(pin.programData?.accountSha256, sha256(bytes));
  const { deployedSlot: _, ...rebuilt } = pin;
  assert.deepEqual(await upgradeablePin({ program: PROGRAM, code, slot: 77n, upgradeAuthority: null }), rebuilt);
});

test("a program made final keeps its former authority's bytes after the None flag, and its pin hashes them", async () => {
  // Loader v3 rewrites only the Option tag when the authority is removed (set-upgrade-authority
  // --final): the 32 bytes that held the authority stay as they were.
  const bytes = programData(31, AUTHORITY, code);
  bytes[12] = 0;
  const { rpc } = await chain(bytes);
  const pin = await deployedProgramPin(rpc, PROGRAM, code, null);
  assert.equal(pin.programData?.upgradeAuthority, null);
  assert.equal(pin.programData?.accountSha256, sha256(bytes));
});

test("refuses a deployment that is not the local build or has another upgrade authority", async () => {
  const other = Uint8Array.from(code); other[8] = 9;
  for (const [bytes, authority] of [
    [programData(5, AUTHORITY, other), AUTHORITY], // other code
    [programData(5, AUTHORITY, Uint8Array.from([...code, 1])), AUTHORITY], // nonzero padding
    [programData(5, AUTHORITY, code), null], // still upgradeable, expected final
    [programData(5, null, code), AUTHORITY], // final, expected upgradeable
  ] as const) {
    const { rpc } = await chain(bytes);
    await assert.rejects(deployedProgramPin(rpc, PROGRAM, code, authority));
  }
});

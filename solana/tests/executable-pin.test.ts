// The executable pin: computed from the bytes a chain holds (and, for a program this deployer
// built, its local build), and verified against those bytes. One module owns the loader
// layout for both directions, so a pin it writes is a pin it admits.
import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { address, getAddressEncoder, getProgramDerivedAddress, type Address } from "@solana/kit";
import { executablePinFromChainV1, loaderV3AccountsV1, verifyExecutablePinV1, UPGRADEABLE_LOADER,
  type ExecutableAccountsV1 } from "../client/executable-pin.js";

const PROGRAM = address("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");
const AUTHORITY = address("F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ");
const LEGACY = address("BPFLoader2111111111111111111111111111111111");
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
const code = Uint8Array.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 3, 4, 5]);

/** Loader-v3 accounts written out by hand: Program (kind 2, ProgramData address) and
 * ProgramData (kind 3, slot, Option tag, 32 authority bytes, code). */
async function chain(slot: number, tag: 0 | 1, authorityBytes: Uint8Array, body: Uint8Array): Promise<ExecutableAccountsV1> {
  const [data] = await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER,
    seeds: [getAddressEncoder().encode(PROGRAM)] });
  const program = Uint8Array.from([2, 0, 0, 0, ...getAddressEncoder().encode(data)]);
  const programData = Uint8Array.from([3, 0, 0, 0, slot & 0xff, (slot >> 8) & 0xff, 0, 0, 0, 0, 0, 0,
    tag, ...authorityBytes, ...body]);
  return { program: { owner: UPGRADEABLE_LOADER, executable: true, bytes: program },
    programData: { address: data, owner: UPGRADEABLE_LOADER, executable: false, bytes: programData } };
}
const authorityBytes = (value: Address) => Uint8Array.from(getAddressEncoder().encode(value));

test("a pin computed from an upgradeable program's chain bytes and local build verifies against them", async () => {
  const accounts = await chain(300, 1, authorityBytes(AUTHORITY), Uint8Array.from([...code, 0, 0, 0]));
  const { pin, deployedSlot } = await executablePinFromChainV1(PROGRAM, accounts, { code, upgradeAuthority: AUTHORITY });
  assert.equal(deployedSlot, 300n);
  assert.deepEqual(pin, { owner: UPGRADEABLE_LOADER, accountSha256: sha256(accounts.program.bytes),
    codeSha256: sha256(Uint8Array.from([...code, 0, 0, 0])),
    programData: { address: accounts.programData!.address, accountSha256: sha256(accounts.programData!.bytes),
      upgradeAuthority: AUTHORITY } });
  await verifyExecutablePinV1(PROGRAM, pin, accounts, 300n);
});

test("a --final program keeps its former authority's bytes; its pin verifies against exactly those bytes", async () => {
  // Loader v3 rewrites only the Option tag when the authority is removed.
  const accounts = await chain(31, 0, authorityBytes(AUTHORITY), code);
  const { pin } = await executablePinFromChainV1(PROGRAM, accounts, { code, upgradeAuthority: null });
  assert.equal(pin.programData?.upgradeAuthority, null);
  assert.equal(pin.programData?.accountSha256, sha256(accounts.programData!.bytes));
  await verifyExecutablePinV1(PROGRAM, pin, accounts, 31n);
  // The same final program with zeroed authority bytes is another account: it does not verify.
  const zeroed = await chain(31, 0, new Uint8Array(32), code);
  await assert.rejects(verifyExecutablePinV1(PROGRAM, pin, zeroed, 31n), /ProgramData/);
});

test("installed loader-v3 accounts give the pin their chain bytes give, for a live and a final program", async () => {
  for (const [authority, former] of [[AUTHORITY, undefined], [null, AUTHORITY], [null, undefined]] as const) {
    const installed = await loaderV3AccountsV1({ program: PROGRAM, code, slot: 9n, upgradeAuthority: authority,
      dataLength: code.length + 2, ...(former ? { formerAuthority: former } : {}) });
    const handWritten = await chain(9, authority ? 1 : 0, authorityBytes(authority ?? former ?? address("11111111111111111111111111111111")),
      Uint8Array.from([...code, 0, 0]));
    assert.deepEqual(installed, handWritten);
    const { pin } = await executablePinFromChainV1(PROGRAM, installed, { code, upgradeAuthority: authority });
    await verifyExecutablePinV1(PROGRAM, pin, handWritten, 9n);
  }
});

test("a legacy-loader program's pin is its account bytes, and verifies against them", async () => {
  const accounts: ExecutableAccountsV1 = { program: { owner: LEGACY, executable: true, bytes: code } };
  const { pin, deployedSlot } = await executablePinFromChainV1(PROGRAM, accounts);
  assert.equal(deployedSlot, undefined);
  assert.deepEqual(pin, { owner: LEGACY, accountSha256: sha256(code), codeSha256: sha256(code) });
  await verifyExecutablePinV1(PROGRAM, pin, accounts, 0n);
});

test("computing refuses chain bytes that are not the local build or its intended authority", async () => {
  const other = Uint8Array.from(code); other[8] = 9;
  for (const [accounts, authority] of [
    [await chain(5, 1, authorityBytes(AUTHORITY), other), AUTHORITY],
    [await chain(5, 1, authorityBytes(AUTHORITY), Uint8Array.from([...code, 1])), AUTHORITY],
    [await chain(5, 1, authorityBytes(AUTHORITY), code), null],
    [await chain(5, 0, authorityBytes(AUTHORITY), code), AUTHORITY],
  ] as const) await assert.rejects(executablePinFromChainV1(PROGRAM, accounts, { code, upgradeAuthority: authority }));
});

test("verifying refuses changed code, slot, authority, link, owner and a deployment after the read", async () => {
  const accounts = await chain(40, 1, authorityBytes(AUTHORITY), code);
  const { pin } = await executablePinFromChainV1(PROGRAM, accounts, { code, upgradeAuthority: AUTHORITY });
  const changed = (index: number, value: number): ExecutableAccountsV1 => {
    const bytes = Uint8Array.from(accounts.programData!.bytes); bytes[index] = value;
    return { ...accounts, programData: { ...accounts.programData!, bytes } };
  };
  const link = Uint8Array.from(accounts.program.bytes); link[5] ^= 1;
  for (const [name, variant, slot] of [
    ["code", changed(45 + 8, 9), 40n], ["slot", changed(4, 41), 41n], ["authority tag", changed(12, 0), 40n],
    ["link", { ...accounts, program: { ...accounts.program, bytes: link } }, 40n],
    ["owner", { ...accounts, program: { ...accounts.program, owner: LEGACY } }, 40n],
    ["not executable", { ...accounts, program: { ...accounts.program, executable: false } }, 40n],
    ["ProgramData missing", { program: accounts.program }, 40n],
    ["deployed after the read", accounts, 39n],
  ] as const) await assert.rejects(verifyExecutablePinV1(PROGRAM, pin, variant, slot), /Deployment admission/, name);
});

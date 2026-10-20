// The executable pin of a program: which loader owns it and the SHA-256 of the exact account
// bytes the chain holds (for loader v3, of the Program account, the whole ProgramData account
// and its code). This module is the only place that knows the loader account layouts. It
// computes a pin from chain bytes (and, for a program the deployer built, the local build) and
// verifies chain bytes against a pin, so a pin it writes is one admission accepts.
//
// It performs no RPC: callers read the accounts and hand their bytes in.
import { createHash } from "node:crypto";
import {
  address,
  getAddressDecoder,
  getAddressEncoder,
  getProgramDerivedAddress,
  type Address,
} from "@solana/kit";

/** Pins come from a trusted deployment manifest, never from the RPC being admitted.
 * Hashes include the exact allocated account bytes (and padding), not a build template. */
export interface NativeExecutablePinV1 {
  owner: Address;
  accountSha256: string;
  codeSha256: string;
  programData?: { address: Address; accountSha256: string; upgradeAuthority: Address | null };
}
/** One account as the chain holds it. */
export interface ExecutableAccountV1 { owner: Address; executable: boolean; bytes: Uint8Array }
/** A program account and, for loader v3, its ProgramData account. */
export interface ExecutableAccountsV1 {
  program: ExecutableAccountV1;
  programData?: ExecutableAccountV1 & { address: Address };
}

export const UPGRADEABLE_LOADER = address("BPFLoaderUpgradeab1e11111111111111111111111");
export const LEGACY_LOADERS: ReadonlyArray<Address> = [address("BPFLoader1111111111111111111111111111111111"),
  address("BPFLoader2111111111111111111111111111111111")];
/** Loader-v3 UpgradeableLoaderState: Program = kind u32 (2) + ProgramData address (36 bytes);
 * ProgramData = kind u32 (3) + slot u64 + Option tag u8 + 32 authority bytes, then the code. */
const PROGRAM_ACCOUNT = 36;
const PROGRAM_DATA_METADATA = 45;
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;
const isElf = (bytes: Uint8Array) => bytes.length >= 4 && bytes[0] === 0x7f && bytes[1] === 0x45
  && bytes[2] === 0x4c && bytes[3] === 0x46;

/** The canonical ProgramData address of a loader-v3 program. */
export async function programDataAddressV1(program: Address): Promise<Address> {
  return (await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER,
    seeds: [getAddressEncoder().encode(program)] }))[0];
}

/** The ProgramData address a loader-v3 Program account links, or undefined when the bytes are
 * not a Program account. */
export function linkedProgramDataV1(programAccount: Uint8Array): Address | undefined {
  if (programAccount.length !== PROGRAM_ACCOUNT || readU32(programAccount, 0) !== 2) return undefined;
  return getAddressDecoder().decode(programAccount.subarray(4, PROGRAM_ACCOUNT));
}

const readU32 = (bytes: Uint8Array, offset: number) =>
  new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(offset, true);

/** The decoded ProgramData metadata, or undefined when the bytes are not ProgramData. */
function decodeProgramData(bytes: Uint8Array) {
  if (bytes.length <= PROGRAM_DATA_METADATA || readU32(bytes, 0) !== 3 || bytes[12]! > 1) return undefined;
  const slot = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getBigUint64(4, true);
  const upgradeAuthority = bytes[12] === 0 ? null : getAddressDecoder().decode(bytes.subarray(13, PROGRAM_DATA_METADATA));
  return { slot, upgradeAuthority, code: bytes.subarray(PROGRAM_DATA_METADATA) };
}

/** The accounts loader v3 holds for `code` deployed at `slot` with `upgradeAuthority` (null once
 * final) in a ProgramData account of `dataLength` bytes of code space (the deploy's max length;
 * the code is zero padded to it). A program made final keeps its former authority's 32 bytes
 * after the None tag: pass it as `formerAuthority`. */
export async function loaderV3AccountsV1(options: { program: Address; code: Uint8Array; slot: bigint;
  upgradeAuthority: Address | null; dataLength?: number; formerAuthority?: Address }): Promise<ExecutableAccountsV1> {
  const length = options.dataLength ?? options.code.length;
  if (length < options.code.length) throw new Error("ProgramData is shorter than the program");
  if (options.upgradeAuthority !== null && options.formerAuthority !== undefined)
    throw new Error("Only a final program has a former authority");
  const data = await programDataAddressV1(options.program);
  const program = new Uint8Array(PROGRAM_ACCOUNT);
  program[0] = 2;
  program.set(getAddressEncoder().encode(data), 4);
  const bytes = new Uint8Array(PROGRAM_DATA_METADATA + length);
  bytes[0] = 3;
  new DataView(bytes.buffer).setBigUint64(4, options.slot, true);
  if (options.upgradeAuthority !== null) bytes[12] = 1;
  const authority = options.upgradeAuthority ?? options.formerAuthority;
  if (authority !== undefined) bytes.set(getAddressEncoder().encode(authority), 13);
  bytes.set(options.code, PROGRAM_DATA_METADATA);
  return { program: { owner: UPGRADEABLE_LOADER, executable: true, bytes: program },
    programData: { address: data, owner: UPGRADEABLE_LOADER, executable: false, bytes } };
}

/** The pin of the program the chain holds as `accounts`. With `build`, the chain must hold
 * exactly that local code (zero padded for loader v3) under the intended upgrade authority;
 * without it (a program the network provides) the pin records the chain as it is. The pin
 * hashes the accounts as the chain holds them, and is verified against them before it is
 * returned. `deployedSlot` is the loader-v3 deployment slot. */
export async function executablePinFromChainV1(program: Address, accounts: ExecutableAccountsV1,
  build?: { code: Uint8Array; upgradeAuthority: Address | null }):
  Promise<{ pin: NativeExecutablePinV1; deployedSlot?: bigint }> {
  const { owner, bytes, executable } = accounts.program;
  if (!executable) throw new Error(`${program} is not executable`);
  if (owner !== UPGRADEABLE_LOADER) {
    if (!LEGACY_LOADERS.includes(owner)) throw new Error(`${program} is owned by an unsupported loader`);
    if (build && (build.upgradeAuthority !== null || Buffer.compare(bytes, build.code) !== 0))
      throw new Error(`${program} does not hold the local build`);
    const pin = { owner, accountSha256: sha256(bytes), codeSha256: sha256(bytes) };
    await verifyExecutablePinV1(program, pin, accounts);
    return { pin };
  }
  const linked = linkedProgramDataV1(bytes);
  const data = accounts.programData;
  if (!linked || !data || data.address !== linked) throw new Error(`${program} is not a loader-v3 program`);
  const metadata = decodeProgramData(data.bytes);
  if (!metadata) throw new Error(`${program} has no ProgramData`);
  if (build) {
    if (metadata.code.length < build.code.length || Buffer.compare(metadata.code.subarray(0, build.code.length), build.code) !== 0
      || metadata.code.subarray(build.code.length).some(Boolean))
      throw new Error(`${program} does not hold the local build`);
    if (metadata.upgradeAuthority !== build.upgradeAuthority)
      throw new Error(`${program} upgrade authority is ${metadata.upgradeAuthority ?? "none"}, not ${build.upgradeAuthority ?? "none"}`);
  }
  const pin = { owner, accountSha256: sha256(bytes), codeSha256: sha256(metadata.code),
    programData: { address: linked, accountSha256: sha256(data.bytes), upgradeAuthority: metadata.upgradeAuthority } };
  await verifyExecutablePinV1(program, pin, accounts, metadata.slot);
  return { pin, deployedSlot: metadata.slot };
}

/** Requires `accounts` to be exactly the pinned program: its loader and executable flag, its
 * account hash, for loader v3 the canonical ProgramData link, the upgrade authority and
 * ProgramData hash, and an ELF whose hash is the code pin. With `contextSlot` (the finalized
 * slot the accounts were read at, as admission passes it) the deployment must be no later than
 * the read. Returns the code. */
export async function verifyExecutablePinV1(program: Address, pin: NativeExecutablePinV1,
  accounts: ExecutableAccountsV1, contextSlot?: bigint): Promise<Uint8Array> {
  const account = accounts.program;
  if (account.owner !== pin.owner || !account.executable)
    throw new Error("Deployment admission account owner/executable/encoding differs");
  if (sha256(account.bytes) !== pin.accountSha256) throw new Error("Deployment admission executable account hash differs");
  let code = account.bytes;
  if (pin.programData) {
    const linked = linkedProgramDataV1(account.bytes);
    if (!linked || linked !== pin.programData.address || linked !== await programDataAddressV1(program))
      throw new Error("Deployment admission ProgramData link differs");
    const data = accounts.programData;
    if (!data || data.address !== linked || data.owner !== UPGRADEABLE_LOADER || data.executable)
      throw new Error("Deployment admission account owner/executable/encoding differs");
    const metadata = decodeProgramData(data.bytes);
    if (!metadata || (contextSlot !== undefined && metadata.slot > contextSlot)
      || metadata.upgradeAuthority !== pin.programData.upgradeAuthority || sha256(data.bytes) !== pin.programData.accountSha256)
      throw new Error("Deployment admission ProgramData metadata/hash/upgrade authority differs");
    code = metadata.code;
  }
  if (!isElf(code) || sha256(code) !== pin.codeSha256) throw new Error("Deployment admission program code hash differs");
  return code;
}

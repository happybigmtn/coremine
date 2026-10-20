// What a founder does on a network after `solana program deploy`: send the prepared
// create_currency_v3 instruction, then write the worker's deployment manifest (the
// prepared admission block plus the executable pins of the four programs).
//
// Pins of the mining and Gate programs are rebuilt from the local build, never from the
// RPC: only the ProgramData account's deployment slot and allocated length are read from
// the chain, and the deployed code must equal the local file byte for byte. The token and
// associated-token programs are the network's own; their pins are recorded from the chain.
import { createHash } from "node:crypto";
import {
  appendTransactionMessageInstructions,
  createTransactionMessage,
  getAddressDecoder,
  getAddressEncoder,
  getBase64EncodedWireTransaction,
  getProgramDerivedAddress,
  getSignatureFromTransaction,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  address,
  type Address,
  type Signature,
  type TransactionSigner,
  type createSolanaRpc,
} from "@solana/kit";
import type { NativeExecutablePinV1 } from "./native-client.js";

type Rpc = ReturnType<typeof createSolanaRpc>;
export const UPGRADEABLE_LOADER = address("BPFLoaderUpgradeab1e11111111111111111111111");
/** Loader-v3 ProgramData metadata: kind (u32), slot (u64), Option<authority>. */
const PROGRAM_DATA_METADATA = 45;
const sha256 = (bytes: Uint8Array) => `0x${createHash("sha256").update(bytes).digest("hex")}`;

/** The loader-v3 Program and ProgramData accounts of `code` deployed at `slot` with
 * `upgradeAuthority` (null once final), in a ProgramData account of `dataLength` bytes of
 * code space (the deploy's max length; the code is zero padded to it). */
export async function upgradeablePin(options: { program: Address; code: Uint8Array; slot: bigint;
  upgradeAuthority: Address | null; dataLength?: number }): Promise<NativeExecutablePinV1> {
  const length = options.dataLength ?? options.code.length;
  if (length < options.code.length) throw new Error("ProgramData is shorter than the program");
  const [programData] = await getProgramDerivedAddress({ programAddress: UPGRADEABLE_LOADER,
    seeds: [getAddressEncoder().encode(options.program)] });
  const account = new Uint8Array(36);
  account[0] = 2; // Program
  account.set(getAddressEncoder().encode(programData), 4);
  const data = new Uint8Array(PROGRAM_DATA_METADATA + length);
  data[0] = 3; // ProgramData
  new DataView(data.buffer).setBigUint64(4, options.slot, true);
  if (options.upgradeAuthority !== null) {
    data[12] = 1;
    data.set(getAddressEncoder().encode(options.upgradeAuthority), 13);
  }
  data.set(options.code, PROGRAM_DATA_METADATA);
  return { owner: UPGRADEABLE_LOADER, accountSha256: sha256(account), codeSha256: sha256(data.slice(PROGRAM_DATA_METADATA)),
    programData: { address: programData, accountSha256: sha256(data), upgradeAuthority: options.upgradeAuthority } };
}

async function accountBytes(rpc: Rpc, key: Address) {
  const { value } = await rpc.getAccountInfo(key, { encoding: "base64", commitment: "finalized" }).send();
  if (!value) throw new Error(`account ${key} is missing`);
  return { owner: value.owner, executable: value.executable,
    bytes: new Uint8Array(Buffer.from(value.data[0], "base64")) };
}

/** The pin of a program the network provides (the token and associated-token programs),
 * as the chain holds it now. */
export async function recordedPin(rpc: Rpc, program: Address): Promise<NativeExecutablePinV1> {
  const account = await accountBytes(rpc, program);
  if (account.owner !== UPGRADEABLE_LOADER)
    return { owner: account.owner, accountSha256: sha256(account.bytes), codeSha256: sha256(account.bytes) };
  const programData = getAddressDecoder().decode(account.bytes.slice(4, 36));
  const data = (await accountBytes(rpc, programData)).bytes;
  return { owner: account.owner, accountSha256: sha256(account.bytes), codeSha256: sha256(data.slice(PROGRAM_DATA_METADATA)),
    programData: { address: programData, accountSha256: sha256(data),
      upgradeAuthority: data[12] === 0 ? null : getAddressDecoder().decode(data.slice(13, 45)) } };
}

/** The pin of a program this deployer deployed with `solana program deploy`: the local build
 * and the upgrade authority the deployer intends (null once final). The chain supplies only
 * the deployment slot and the allocated length, and must hold exactly the local code. */
export async function deployedProgramPin(rpc: Rpc, program: Address, code: Uint8Array,
  upgradeAuthority: Address | null): Promise<NativeExecutablePinV1 & { deployedSlot: bigint }> {
  const account = await accountBytes(rpc, program);
  if (account.owner !== UPGRADEABLE_LOADER || !account.executable || account.bytes.length !== 36)
    throw new Error(`${program} is not a loader-v3 program`);
  const data = (await accountBytes(rpc, getAddressDecoder().decode(account.bytes.slice(4, 36)))).bytes;
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  if (data.length < PROGRAM_DATA_METADATA + code.length || view.getUint32(0, true) !== 3)
    throw new Error(`${program} has no ProgramData that can hold the local build`);
  const deployed = data.slice(PROGRAM_DATA_METADATA);
  if (Buffer.compare(deployed.slice(0, code.length), code) !== 0 || deployed.slice(code.length).some(Boolean))
    throw new Error(`${program} does not hold the local build`);
  const authority = data[12] === 0 ? null : getAddressDecoder().decode(data.slice(13, 45));
  if (authority !== upgradeAuthority)
    throw new Error(`${program} upgrade authority is ${authority ?? "none"}, not ${upgradeAuthority ?? "none"}`);
  // The ProgramData bytes are now known to be the loader metadata, the local code and zero
  // padding. The metadata is hashed as the chain holds it: when an authority is removed, loader
  // v3 rewrites only the Option tag and leaves the former authority's 32 bytes in place.
  const slot = view.getBigUint64(4, true);
  const pin = await upgradeablePin({ program, code, slot, upgradeAuthority, dataLength: deployed.length });
  return { ...pin, programData: { ...pin.programData!, accountSha256: sha256(data) }, deployedSlot: slot };
}

/** The founder signs and sends the prepared create_currency_v3 instruction and waits until
 * it is finalized. */
export async function sendPreparedCurrency(rpc: Rpc, instruction: { programAddress: Address;
  accounts: ReadonlyArray<{ address: Address; role: number }>; dataBase64: string }, founder: TransactionSigner,
  waitMs = 120_000): Promise<{ signature: Signature; slot: bigint; feeLamports: bigint }> {
  const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
  const transaction = await signTransactionMessageWithSigners(appendTransactionMessageInstructions([{
    programAddress: instruction.programAddress, accounts: instruction.accounts as never,
    data: new Uint8Array(Buffer.from(instruction.dataBase64, "base64")) }],
  setTransactionMessageLifetimeUsingBlockhash(lifetime, setTransactionMessageFeePayerSigner(founder,
    createTransactionMessage({ version: 0 })))));
  const signature = getSignatureFromTransaction(transaction);
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction), { encoding: "base64" }).send();
  for (const deadline = Date.now() + waitMs; Date.now() < deadline;) {
    const [status] = (await rpc.getSignatureStatuses([signature]).send()).value;
    if (status?.err) throw new Error(`transaction ${signature} failed: ${JSON.stringify(status.err)}`);
    if (status?.confirmationStatus === "finalized") {
      const landed = await rpc.getTransaction(signature, { commitment: "finalized", encoding: "json",
        maxSupportedTransactionVersion: 0 }).send();
      return { signature, slot: status.slot, feeLamports: landed?.meta?.fee ?? 0n };
    }
    await new Promise((done) => setTimeout(done, 500));
  }
  throw new Error(`transaction ${signature} was not finalized`);
}

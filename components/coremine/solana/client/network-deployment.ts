// What a founder does on a network after `solana program deploy`: send the prepared
// create_currency_v3 instruction, then write the worker's deployment manifest (the
// prepared admission block plus the executable pins of the four programs).
//
// Pins of the mining and Gate programs are bound to the local build: the chain supplies only
// the ProgramData account's deployment slot, allocated length and loader metadata, and the
// deployed code must equal the local file byte for byte. The token and associated-token
// programs are the network's own; their pins are recorded from the chain. The pin module
// (executable-pin.ts) computes and verifies every pin, so a written pin is an admitted one.
import {
  appendTransactionMessageInstructions,
  createTransactionMessage,
  getBase64EncodedWireTransaction,
  getSignatureFromTransaction,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type Signature,
  type TransactionSigner,
  type createSolanaRpc,
} from "@solana/kit";
import { executablePinFromChainV1, linkedProgramDataV1, loaderV3AccountsV1, UPGRADEABLE_LOADER,
  type ExecutableAccountsV1, type NativeExecutablePinV1 } from "./executable-pin.js";

type Rpc = ReturnType<typeof createSolanaRpc>;
export { UPGRADEABLE_LOADER };

/** The pin of `code` installed by loader v3 at `slot` with `upgradeAuthority` (null once final),
 * in a ProgramData account of `dataLength` bytes of code space (the deploy's max length; the
 * code is zero padded to it): the pin of the accounts loader v3 writes for it. */
export async function upgradeablePin(options: Parameters<typeof loaderV3AccountsV1>[0]): Promise<NativeExecutablePinV1> {
  return (await executablePinFromChainV1(options.program, await loaderV3AccountsV1(options),
    { code: options.code, upgradeAuthority: options.upgradeAuthority })).pin;
}

async function chainAccount(rpc: Rpc, key: Address) {
  const { value } = await rpc.getAccountInfo(key, { encoding: "base64", commitment: "finalized" }).send();
  if (!value) throw new Error(`account ${key} is missing`);
  return { owner: value.owner, executable: value.executable, bytes: new Uint8Array(Buffer.from(value.data[0], "base64")) };
}
/** A program's account and, when it is a loader-v3 Program, the ProgramData it links. */
async function programAccounts(rpc: Rpc, program: Address): Promise<ExecutableAccountsV1> {
  const account = await chainAccount(rpc, program);
  const linked = account.owner === UPGRADEABLE_LOADER ? linkedProgramDataV1(account.bytes) : undefined;
  return { program: account, ...(linked ? { programData: { address: linked, ...await chainAccount(rpc, linked) } } : {}) };
}

/** The pin of a program the network provides (the token and associated-token programs),
 * as the chain holds it now. */
export async function recordedPin(rpc: Rpc, program: Address): Promise<NativeExecutablePinV1> {
  return (await executablePinFromChainV1(program, await programAccounts(rpc, program))).pin;
}

/** The pin of a program this deployer deployed with `solana program deploy`: the local build
 * and the upgrade authority the deployer intends (null once final). The chain supplies only
 * the deployment slot, the allocated length and, once final, the former authority's bytes
 * loader v3 leaves in place; it must hold exactly the local code. */
export async function deployedProgramPin(rpc: Rpc, program: Address, code: Uint8Array,
  upgradeAuthority: Address | null): Promise<NativeExecutablePinV1 & { deployedSlot: bigint }> {
  const accounts = await programAccounts(rpc, program);
  if (accounts.program.owner !== UPGRADEABLE_LOADER || !accounts.programData)
    throw new Error(`${program} is not a loader-v3 program`);
  const { pin, deployedSlot } = await executablePinFromChainV1(program, accounts, { code, upgradeAuthority });
  return { ...pin, deployedSlot: deployedSlot! };
}

/** The founder signs and sends the prepared create_currency_v3 instruction and waits until
 * it is finalized. */
export async function sendPreparedCurrency(rpc: Rpc, instruction: { programAddress: Address;
  accounts?: Instruction["accounts"]; dataBase64: string }, founder: TransactionSigner,
  waitMs = 120_000): Promise<{ signature: Signature; slot: bigint; feeLamports: bigint }> {
  const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
  const transaction = await signTransactionMessageWithSigners(appendTransactionMessageInstructions([{
    programAddress: instruction.programAddress, accounts: instruction.accounts ?? [],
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

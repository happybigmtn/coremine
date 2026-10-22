// A LiteSVM chain holding a Coremine coin's mint (authority: the Gate's supply PDA) and a funded
// player, with the readers and senders the game kit's tests and the documented examples use.
import {
  appendTransactionMessageInstructions,
  createTransactionMessage,
  generateKeyPairSigner,
  pipe,
  setTransactionMessageFeePayerSigner,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type KeyPairSigner,
} from "@solana/kit";
import { getMintEncoder, getTokenEncoder, TOKEN_PROGRAM_ADDRESS, AccountState } from "@solana-program/token";
import { LiteSVM, FailedTransactionMetadata } from "litesvm";
import { nativeSupplyAddress, playerTokenAccount, type AccountReader, type CoremineCoin } from "../client/game-kit.js";

const LAMPORTS = 10_000_000_000n;

export function reader(svm: LiteSVM): AccountReader {
  return async (key) => {
    const account = svm.getAccount(key);
    return account.exists ? { owner: account.programAddress, data: new Uint8Array(account.data) } : null;
  };
}

export async function send(svm: LiteSVM, payer: KeyPairSigner, instructions: Instruction[]) {
  const transaction = await signTransactionMessageWithSigners(pipe(
    createTransactionMessage({ version: 0 }),
    (message) => setTransactionMessageFeePayerSigner(payer, message),
    (message) => svm.setTransactionMessageLifetimeUsingLatestBlockhash(message),
    (message) => appendTransactionMessageInstructions(instructions, message)));
  const result = svm.sendTransaction(transaction);
  if (result instanceof FailedTransactionMetadata) throw new Error(`transaction failed: ${result.toString()}`);
  svm.expireBlockhash();
  return result;
}

/** A chain holding the coin's mint (authority: the supply PDA) and `funded` of it for `player`. */
export async function chain(coin: CoremineCoin, options: { mintAuthority?: Address; freezeAuthority?: Address | null;
  decimals?: number; funded?: bigint } = {}) {
  const svm = new LiteSVM();
  const player = await generateKeyPairSigner();
  const operator = await generateKeyPairSigner();
  for (const signer of [player, operator]) svm.airdrop(signer.address, LAMPORTS as never);
  // The currency account, owned by the mining program (its contents are not read by the kit).
  svm.setAccount({ address: coin.currency, programAddress: coin.miningProgram, executable: false,
    lamports: 1_000_000n as never, data: new Uint8Array(8), space: 8n } as never);
  const mintAuthority = options.mintAuthority ?? await nativeSupplyAddress(coin);
  const mintData = getMintEncoder().encode({ mintAuthority, supply: options.funded ?? 0n,
    decimals: options.decimals ?? coin.decimals, isInitialized: true, freezeAuthority: options.freezeAuthority ?? null });
  svm.setAccount({ address: coin.mint, programAddress: TOKEN_PROGRAM_ADDRESS, executable: false,
    lamports: svm.minimumBalanceForRentExemption(BigInt(mintData.length)) as never, data: new Uint8Array(mintData),
    space: BigInt(mintData.length) } as never);
  if (options.funded) {
    const tokenData = getTokenEncoder().encode({ mint: coin.mint, owner: player.address, amount: options.funded,
      delegate: null, state: AccountState.Initialized, isNative: null, delegatedAmount: 0n, closeAuthority: null });
    svm.setAccount({ address: await playerTokenAccount(coin, player.address), programAddress: TOKEN_PROGRAM_ADDRESS,
      executable: false, lamports: svm.minimumBalanceForRentExemption(BigInt(tokenData.length)) as never,
      data: new Uint8Array(tokenData), space: BigInt(tokenData.length) } as never);
  }
  return { svm, player, operator };
}


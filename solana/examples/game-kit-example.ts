// The game-integration samples, as one runnable file. docs/game-integration.md shows each
// `#region` verbatim (tests/docs-sync.test.ts checks that), and tests/game-kit-example.test.ts
// runs every function here against LiteSVM, so the documented code is the tested code.
import { createSolanaRpc, type Address, type Instruction, type TransactionSigner } from "@solana/kit";
import {
  COREMINE_DEVNET,
  depositInstructions,
  formatBaseUnits,
  payoutInstructions,
  playerBalance,
  rpcAccountReader,
  spawnWorker,
  stopWorker,
  toBaseUnits,
  verifyCoin,
  workerStatus,
  writeWorkerConfig,
  type AccountReader,
  type CoremineCoin,
} from "../client/game-kit.js";

/** Sends instructions in one transaction signed by `payer`: the game's own pipeline. */
export type Send = (payer: TransactionSigner, instructions: Instruction[]) => Promise<void>;

export function devnetReader(rpcUrl: string): AccountReader {
  // #region reader
  const read = rpcAccountReader(createSolanaRpc(rpcUrl)); // reads at finalized commitment
  // #endregion reader
  return read;
}

export async function checkCoin(read: AccountReader, coin: CoremineCoin = COREMINE_DEVNET) {
  // #region check
  // At startup: refuse to run against a mint that is not the Coremine coin.
  const { decimals, supply } = await verifyCoin(read, coin); // throws CoinMismatch
  console.log(`${coin.symbol}: ${formatBaseUnits(supply, decimals)} in existence`);
  // #endregion check
  return { decimals, supply };
}

export function amounts() {
  // #region amounts
  const stake = toBaseUnits("2.5", 6);       // 2_500_000n; refuses "1e3", "-1", 7+ decimals
  const shown = formatBaseUnits(333_333_333n, 6); // "333.333333"
  // #endregion amounts
  return { stake, shown };
}

export async function balanceOf(read: AccountReader, player: Address, coin: CoremineCoin = COREMINE_DEVNET) {
  // #region balance
  const units = await playerBalance(read, coin, player); // 0n when the player has no account
  // #endregion balance
  return units;
}

export async function deposit(send: Send, player: TransactionSigner, vaultOwner: Address,
  coin: CoremineCoin = COREMINE_DEVNET) {
  // #region deposit
  // The player stakes 2.5 coins into the game's vault (the vault owner's token account).
  const instructions = await depositInstructions({ coin, player, vaultOwner,
    amount: toBaseUnits("2.5", coin.decimals) });
  await send(player, instructions); // the player signs and pays
  // #endregion deposit
}

export async function payout(send: Send, operator: TransactionSigner, winner: Address,
  coin: CoremineCoin = COREMINE_DEVNET) {
  // #region payout
  // An operator-held vault pays 1 coin to a winner, creating their token account if needed.
  const instructions = await payoutInstructions({ coin, vaultAuthority: operator, player: winner,
    amount: toBaseUnits("1", coin.decimals) });
  await send(operator, instructions);
  // #endregion payout
}

export async function mine(directory: string, recipient: Address, coin: CoremineCoin = COREMINE_DEVNET) {
  // #region mine
  await writeWorkerConfig(`${directory}/worker.json`, { coin,
    rpcUrls: ["https://api.devnet.solana.com", "https://devnet.rpcpool.com"],
    keypairPath: "id.json",                  // the fee payer, mode 0600
    recipient,                               // rewards go here; its key is never needed
    deploymentManifest: "../solana/deployments/devnet-manifest.json",
    minerExecutable: "../perp_miner/build/perp-miner", stateRoot: "state" });
  await spawnWorker(`${directory}/worker.json`, `${directory}/worker.log`); // detached
  const { output } = await workerStatus(`${directory}/worker.json`);      // epochs, totals, budget
  await stopWorker(`${directory}/worker.json`);                           // stops between steps
  // #endregion mine
  return output;
}

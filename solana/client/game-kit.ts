// The game kit: what a game needs to use a Coremine coin, and nothing else. It names a
// deployed coin, checks the mint on chain (decimals, the Gate's supply PDA as the only mint
// authority, no freeze authority), reads player balances, builds deposit and payout
// instructions for a game vault, and starts, inspects and stops the mining worker.
//
// The kit signs and sends nothing itself: instruction builders return Kit instructions for
// the game's own transaction pipeline, and reads go through an AccountReader so the same code
// runs against an RPC endpoint or LiteSVM. Amounts are base units (bigint) throughout;
// toBaseUnits and formatBaseUnits convert display text without floating point.
import { spawn } from "node:child_process";
import { open, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  address,
  getAddressEncoder,
  getProgramDerivedAddress,
  type Address,
  type Instruction,
  type TransactionSigner,
  type createSolanaRpc,
} from "@solana/kit";
import {
  findAssociatedTokenPda,
  getCreateAssociatedTokenIdempotentInstruction,
  getMintDecoder,
  getTokenDecoder,
  getTransferCheckedInstruction,
} from "@solana-program/token";
import devnet from "../deployments/devnet.json" with { type: "json" };
import devnetR2 from "../deployments/devnet-r2.json" with { type: "json" };
import { runNativeWorkerCommandV1, type NativeWorkerCommandResultV1 } from "./worker.js";
import { PROGRAM, TOKEN_GATE } from "./admitted-deployment.js";

const U64_MAX = (1n << 64n) - 1n;
const CLASSIC_TOKEN = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");

/** A deployed Coremine coin: the programs, the currency account and its SPL mint. */
export interface CoremineCoin {
  cluster: string;
  miningProgram: Address;
  gate: Address;
  currency: Address;
  mint: Address;
  tokenProgram: Address;
  decimals: number;
  symbol: string;
}

const coin = (deployment: typeof devnetR2): CoremineCoin => Object.freeze({
  cluster: deployment.cluster,
  miningProgram: address(deployment.miningProgram),
  gate: address(deployment.gate),
  currency: address(deployment.currency),
  mint: address(deployment.mint),
  tokenProgram: address(deployment.tokenProgram),
  decimals: deployment.decimals,
  symbol: deployment.symbol,
});

/** The games' coin on Solana devnet, r3 (release `v1.1.0-devnet`), from deployments/devnet.json:
 * half its total supply is the team allocation, half is mined. */
export const COREMINE_DEVNET: CoremineCoin = coin(devnet);
/** The r3 team allocation: one claim of the whole airdrop ceiling to the team wallet. */
export const COREMINE_DEVNET_TEAM_ALLOCATION = Object.freeze({
  recipient: address(devnet.teamAllocation.recipient),
  amount: BigInt(devnet.teamAllocation.amount),
  minedLifetime: BigInt(devnet.minedLifetime),
  totalSupplyCeiling: BigInt(devnet.totalSupplyCeiling),
});
/** The first devnet coin (release `solana-devnet-r2`), kept as history; games use COREMINE_DEVNET. */
export const COREMINE_DEVNET_R2: CoremineCoin = coin(devnetR2);

/** An account as the chain holds it, or null when there is none. */
export type AccountReader = (key: Address) => Promise<{ owner: Address; data: Uint8Array } | null>;

/** Reads accounts through a Kit RPC at `commitment` (finalized by default: what a game credits). */
export function rpcAccountReader(rpc: ReturnType<typeof createSolanaRpc>,
  commitment: "processed" | "confirmed" | "finalized" = "finalized"): AccountReader {
  return async (key) => {
    const { value } = await rpc.getAccountInfo(key, { encoding: "base64", commitment }).send();
    return value ? { owner: value.owner, data: new Uint8Array(Buffer.from(value.data[0], "base64")) } : null;
  };
}

/** The chain disagrees with the coin a game was configured with; `reason` is a stable code. */
export class CoinMismatch extends Error {
  constructor(readonly reason: "currency" | "mint_missing" | "mint_owner" | "decimals" | "mint_authority" | "freeze_authority"
    | "token_account", detail: string) {
    super(detail);
    this.name = "CoinMismatch";
  }
}

/** The Gate's NativeSupply PDA of the coin: the mint's only authority. */
export async function nativeSupplyAddress(coin: CoremineCoin): Promise<Address> {
  const [supply] = await getProgramDerivedAddress({ programAddress: coin.gate,
    seeds: [new TextEncoder().encode("native-supply"), getAddressEncoder().encode(coin.currency)] });
  return supply;
}

/** Checks the coin on chain and returns its decimals, supply and authority. A game should run
 * this once at startup: it refuses a currency account the mining program does not own, and a
 * mint that someone other than the Gate could mint, that
 * anyone could freeze, or whose decimals differ from the configured coin. */
export async function verifyCoin(read: AccountReader, coin: CoremineCoin):
  Promise<{ decimals: number; supply: bigint; mintAuthority: Address }> {
  if (coin.tokenProgram !== CLASSIC_TOKEN)
    throw new CoinMismatch("mint_owner", "the game kit supports coins on the classic SPL Token program");
  const currency = await read(coin.currency);
  if (!currency || currency.owner !== coin.miningProgram)
    throw new CoinMismatch("currency", `currency ${coin.currency} is not an account of mining program ${coin.miningProgram}`);
  const account = await read(coin.mint);
  if (!account) throw new CoinMismatch("mint_missing", `mint ${coin.mint} does not exist`);
  if (account.owner !== coin.tokenProgram)
    throw new CoinMismatch("mint_owner", `mint ${coin.mint} is owned by ${account.owner}`);
  const mint = getMintDecoder().decode(account.data);
  if (mint.decimals !== coin.decimals)
    throw new CoinMismatch("decimals", `mint has ${mint.decimals} decimals, the coin says ${coin.decimals}`);
  const supply = await nativeSupplyAddress(coin);
  if (mint.mintAuthority.__option !== "Some" || mint.mintAuthority.value !== supply)
    throw new CoinMismatch("mint_authority", `the mint authority is not the Gate's supply PDA ${supply}`);
  if (mint.freezeAuthority.__option !== "None")
    throw new CoinMismatch("freeze_authority", "the mint has a freeze authority");
  return { decimals: mint.decimals, supply: mint.supply, mintAuthority: supply };
}

function checkedDecimals(decimals: number): void {
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 19)
    throw new RangeError("decimals must be an integer from 0 to 19");
}

/** Base units of a display amount such as "1.5"; refuses signs, exponents, excess precision
 * and anything above u64. */
export function toBaseUnits(text: string, decimals: number): bigint {
  checkedDecimals(decimals);
  const match = /^([0-9]+)(?:\.([0-9]+))?$/.exec(text);
  if (!match) throw new RangeError(`${JSON.stringify(text)} is not a plain decimal amount`);
  const fraction = match[2] ?? "";
  if (fraction.length > decimals) throw new RangeError(`${text} has more than ${decimals} decimals`);
  const units = BigInt(match[1]!) * 10n ** BigInt(decimals) + BigInt(fraction.padEnd(decimals, "0") || "0");
  if (units > U64_MAX) throw new RangeError(`${text} is above the largest token amount`);
  return units;
}

/** The display text of `units`, with trailing zeros dropped ("1.5", "0.000001", "0"). */
export function formatBaseUnits(units: bigint, decimals: number): string {
  checkedDecimals(decimals);
  if (units < 0n) throw new RangeError("amounts are not negative");
  const scale = 10n ** BigInt(decimals);
  const fraction = (units % scale).toString().padStart(decimals, "0").replace(/0+$/, "");
  return fraction ? `${units / scale}.${fraction}` : `${units / scale}`;
}

/** The associated token account of `owner` for the coin (a wallet or a program address). */
export async function playerTokenAccount(coin: CoremineCoin, owner: Address): Promise<Address> {
  const [account] = await findAssociatedTokenPda({ owner, mint: coin.mint, tokenProgram: coin.tokenProgram });
  return account;
}

/** The game vault of `vaultOwner`: its associated token account. The owner is an operator
 * wallet, or a PDA of the game's program when the program pays out by CPI. */
export const gameVaultAddress = playerTokenAccount;

/** The coin balance of `owner`'s associated token account, in base units; 0 when it has none. */
export async function playerBalance(read: AccountReader, coin: CoremineCoin, owner: Address): Promise<bigint> {
  const key = await playerTokenAccount(coin, owner);
  const account = await read(key);
  if (!account) return 0n;
  if (account.owner !== coin.tokenProgram)
    throw new CoinMismatch("token_account", `${key} is not a token account`);
  const token = getTokenDecoder().decode(account.data);
  if (token.mint !== coin.mint || token.owner !== owner)
    throw new CoinMismatch("token_account", `${key} does not hold ${coin.mint} for ${owner}`);
  return token.amount;
}

function checkedAmount(amount: bigint): bigint {
  if (amount <= 0n || amount > U64_MAX) throw new RangeError("the amount must be between 1 and 2^64 - 1 base units");
  return amount;
}

/** A player moves `amount` from their account into the game vault: create the vault account
 * if needed (paid by `payer`, the player by default), then a TransferChecked the player signs. */
export async function depositInstructions(options: { coin: CoremineCoin; player: TransactionSigner;
  vaultOwner: Address; amount: bigint; payer?: TransactionSigner }): Promise<Instruction[]> {
  const { coin, player, vaultOwner } = options;
  const amount = checkedAmount(options.amount);
  const vault = await gameVaultAddress(coin, vaultOwner);
  return [
    getCreateAssociatedTokenIdempotentInstruction({ payer: options.payer ?? player, ata: vault, owner: vaultOwner,
      mint: coin.mint, tokenProgram: coin.tokenProgram }),
    getTransferCheckedInstruction({ source: await playerTokenAccount(coin, player.address), mint: coin.mint,
      destination: vault, authority: player, amount, decimals: coin.decimals },
    { programAddress: coin.tokenProgram }),
  ];
}

/** The game pays `amount` from a vault whose owner signs (`vaultAuthority`, an operator
 * wallet) to `player`, creating the player's account if needed (paid by `payer`, the vault
 * authority by default). A vault owned by a program PDA pays out from inside that program
 * with the same TransferChecked and the PDA's signer seeds (docs/game-integration.md). */
export async function payoutInstructions(options: { coin: CoremineCoin; vaultAuthority: TransactionSigner;
  player: Address; amount: bigint; payer?: TransactionSigner }): Promise<Instruction[]> {
  const { coin, vaultAuthority, player } = options;
  const amount = checkedAmount(options.amount);
  const destination = await playerTokenAccount(coin, player);
  return [
    getCreateAssociatedTokenIdempotentInstruction({ payer: options.payer ?? vaultAuthority, ata: destination,
      owner: player, mint: coin.mint, tokenProgram: coin.tokenProgram }),
    getTransferCheckedInstruction({ source: await gameVaultAddress(coin, vaultAuthority.address), mint: coin.mint,
      destination, authority: vaultAuthority, amount, decimals: coin.decimals },
    { programAddress: coin.tokenProgram }),
  ];
}

/** What a worker config needs; paths are relative to the config file. */
export interface WorkerConfigOptions {
  coin: CoremineCoin;
  /** Two distinct endpoints from different operators: the worker reads finality from both. */
  rpcUrls: readonly [string, string];
  /** The fee payer's Solana CLI keypair file (mode 0600). */
  keypairPath: string;
  /** Where rewards are minted; the worker never needs this key. */
  recipient: Address;
  /** The deployment manifest of the coin's programs (pins), from its deployer. */
  deploymentManifest: string;
  /** The native miner, perp_miner/build/perp-miner. */
  minerExecutable: string;
  stateRoot: string;
  budget?: { maximumFeeLamports: bigint; maximumRentLamports: bigint; reserveLamports: bigint;
    maximumPriorityMicroLamports: bigint };
  pollIntervalMs?: number;
  epochLimit?: number;
}

/** The worker builds every instruction for the program IDs of this source tree (its IDLs).
 * `main` carries placeholder IDs; a release tag such as `v1.0.0-devnet` carries the devnet ones. */
export function workerSupports(coin: CoremineCoin): boolean {
  return coin.miningProgram === PROGRAM && coin.gate === TOKEN_GATE;
}

/** Writes a worker config (mode 0600). The budget defaults to the devnet fleet's. Refuses a
 * coin whose programs this source tree was not built for, which the worker would refuse later. */
export async function writeWorkerConfig(path: string, options: WorkerConfigOptions): Promise<void> {
  if (!workerSupports(options.coin))
    throw new RangeError(`this source tree's worker is built for mining program ${PROGRAM}, not ${options.coin.miningProgram}; `
      + "mine from the coin's release tag (v1.0.0-devnet for devnet)");
  const [first, second] = options.rpcUrls;
  if (first === second) throw new RangeError("rpcUrls must be two distinct endpoints");
  const budget = options.budget ?? { maximumFeeLamports: 10_000n, maximumRentLamports: 30_000_000n,
    reserveLamports: 1_000_000n, maximumPriorityMicroLamports: 0n };
  const config = {
    version: 1, rpcUrls: [first, second], keypairPath: options.keypairPath, currency: options.coin.currency,
    recipient: options.recipient, deploymentManifest: options.deploymentManifest,
    budget: Object.fromEntries(Object.entries(budget).map(([key, value]) => [key, value.toString()])),
    minerExecutable: options.minerExecutable, stateRoot: options.stateRoot,
    pollIntervalMs: String(options.pollIntervalMs ?? 2000),
    ...(options.epochLimit === undefined ? {} : { epochLimit: String(options.epochLimit) }),
  };
  await writeFile(path, JSON.stringify(config, null, 2) + "\n", { mode: 0o600, flag: "w" });
}

/** Runs the worker in this process until it exits (stopped, refused or failed). */
export function runWorker(configPath: string, action: "start" | "resume" = "start"): Promise<NativeWorkerCommandResultV1> {
  return runNativeWorkerCommandV1([action, "--config", configPath]);
}

const PACKAGE_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Starts the worker as a detached child process that outlives the caller (what a game server
 * wants), with its JSON output appended to `logPath`. Use workerStatus and stopWorker on the
 * same config to follow and end it. */
export async function spawnWorker(configPath: string, logPath: string,
  action: "start" | "resume" = "start"): Promise<{ pid: number }> {
  const log = await open(logPath, "a", 0o600);
  try {
    const child = spawn(process.execPath, ["--import", "tsx", join(PACKAGE_ROOT, "client", "worker.ts"), action,
      "--config", resolve(configPath)], { cwd: PACKAGE_ROOT, detached: true, stdio: ["ignore", log.fd, log.fd] });
    const pid = await new Promise<number>((done, fail) => {
      child.once("spawn", () => done(child.pid!));
      child.once("error", fail);
    });
    child.unref();
    return { pid };
  } finally { await log.close(); }
}

/** The worker's JSON status: current epochs, totals and budget left. */
export function workerStatus(configPath: string): Promise<NativeWorkerCommandResultV1> {
  return runNativeWorkerCommandV1(["status", "--config", configPath]);
}

/** Asks a running worker to stop between steps and waits until it has exited. */
export function stopWorker(configPath: string): Promise<NativeWorkerCommandResultV1> {
  return runNativeWorkerCommandV1(["stop", "--config", configPath]);
}

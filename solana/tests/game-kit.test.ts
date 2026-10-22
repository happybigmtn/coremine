// The game kit against LiteSVM's token and associated-token programs: a mint whose authority
// is the Gate's supply PDA, a player funded with the coin, a deposit into a game vault and a
// payout back. Worker control is exercised offline (refusals and a stop with nothing running).
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  appendTransactionMessageInstructions,
  createTransactionMessage,
  generateKeyPairSigner,
  getAddressEncoder,
  getBase58Encoder,
  getProgramDerivedAddress,
  address,
  pipe,
  setTransactionMessageFeePayerSigner,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type KeyPairSigner,
} from "@solana/kit";
import { getMintEncoder, getTokenEncoder, TOKEN_PROGRAM_ADDRESS, AccountState } from "@solana-program/token";
import { LiteSVM, FailedTransactionMetadata } from "litesvm";
import {
  COREMINE_DEVNET,
  COREMINE_DEVNET_R2,
  COREMINE_DEVNET_TEAM_ALLOCATION,
  CoinMismatch,
  depositInstructions,
  formatBaseUnits,
  gameVaultAddress,
  nativeSupplyAddress,
  payoutInstructions,
  playerBalance,
  playerTokenAccount,
  runWorker,
  spawnWorker,
  stopWorker,
  toBaseUnits,
  verifyCoin,
  workerStatus,
  writeWorkerConfig,
  workerSupports,
  type AccountReader,
  type CoremineCoin,
} from "../client/game-kit.js";
import { PROGRAM, TOKEN_GATE } from "../client/admitted-deployment.js";

const LAMPORTS = 10_000_000_000n;

function reader(svm: LiteSVM): AccountReader {
  return async (key) => {
    const account = svm.getAccount(key);
    return account.exists ? { owner: account.programAddress, data: new Uint8Array(account.data) } : null;
  };
}

async function send(svm: LiteSVM, payer: KeyPairSigner, instructions: Instruction[]) {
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
async function chain(coin: CoremineCoin, options: { mintAuthority?: Address; freezeAuthority?: Address | null;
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

test("the devnet coin is r3 on the deployed programs, with r2 kept as history", async () => {
  assert.equal(COREMINE_DEVNET.mint, "BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes");
  assert.equal(COREMINE_DEVNET.currency, "GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT");
  assert.equal(COREMINE_DEVNET.gate, "B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU");
  assert.equal(COREMINE_DEVNET.miningProgram, "268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");
  assert.equal(COREMINE_DEVNET.tokenProgram, TOKEN_PROGRAM_ADDRESS);
  assert.deepEqual([COREMINE_DEVNET.decimals, COREMINE_DEVNET.symbol], [6, "CMR3"]);
  // The r3 currency and mint are the PDAs of its founder, identity and genesis (configs/devnet-r3.json).
  const profile = (await import("../configs/devnet-r3.json", { with: { type: "json" } })).default;
  const [currency] = await getProgramDerivedAddress({ programAddress: COREMINE_DEVNET.miningProgram, seeds: [
    new TextEncoder().encode("native-currency"), getAddressEncoder().encode(address(profile.founder)),
    Buffer.from(profile.identity.slice(2), "hex")] });
  assert.equal(currency, COREMINE_DEVNET.currency);
  const [mint] = await getProgramDerivedAddress({ programAddress: COREMINE_DEVNET.gate, seeds: [
    new TextEncoder().encode("native-mint-v2"), getAddressEncoder().encode(currency), getBase58Encoder().encode(profile.genesis)] });
  assert.equal(mint, COREMINE_DEVNET.mint);
  // Half team allocation, half mined.
  assert.equal(COREMINE_DEVNET_TEAM_ALLOCATION.recipient, "4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT");
  assert.equal(COREMINE_DEVNET_TEAM_ALLOCATION.amount, COREMINE_DEVNET_TEAM_ALLOCATION.minedLifetime);
  assert.equal(COREMINE_DEVNET_TEAM_ALLOCATION.amount, BigInt(profile.airdropCeiling));
  assert.equal(COREMINE_DEVNET_TEAM_ALLOCATION.totalSupplyCeiling, 2n * COREMINE_DEVNET_TEAM_ALLOCATION.minedLifetime);
  assert.equal(COREMINE_DEVNET_R2.mint, "81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn");
  assert.equal(COREMINE_DEVNET_R2.currency, "DXk9VqY689srKkEAKDje1HkH8JTZVYszLA8qunNXZZoF");
});

test("the supply PDA is the Gate's native-supply address of the currency", async () => {
  const [expected] = await getProgramDerivedAddress({ programAddress: COREMINE_DEVNET.gate,
    seeds: [new TextEncoder().encode("native-supply"),
      (await import("@solana/kit")).getAddressEncoder().encode(COREMINE_DEVNET.currency)] });
  assert.equal(await nativeSupplyAddress(COREMINE_DEVNET), expected);
});

test("amounts convert between display text and base units without floating point", () => {
  assert.equal(toBaseUnits("1.5", 6), 1_500_000n);
  assert.equal(toBaseUnits("0.000001", 6), 1n);
  assert.equal(toBaseUnits("1000", 6), 1_000_000_000n);
  assert.throws(() => toBaseUnits("0.0000001", 6), RangeError);
  assert.throws(() => toBaseUnits("-1", 6), RangeError);
  assert.throws(() => toBaseUnits("1e3", 6), RangeError);
  assert.throws(() => toBaseUnits("18446744073709.551616", 6), RangeError);
  assert.equal(formatBaseUnits(1_500_000n, 6), "1.5");
  assert.equal(formatBaseUnits(1n, 6), "0.000001");
  assert.equal(formatBaseUnits(333_333_333n, 6), "333.333333");
  assert.equal(formatBaseUnits(0n, 6), "0");
  assert.equal(formatBaseUnits(7n, 0), "7");
  assert.throws(() => toBaseUnits("1", 1.5), RangeError);
  assert.throws(() => toBaseUnits("1", -1), RangeError);
});

test("verifyCoin admits the mint whose authority is the supply PDA and refuses any other", async () => {
  const coin = COREMINE_DEVNET;
  const good = await chain(coin, { funded: 7n });
  assert.deepEqual(await verifyCoin(reader(good.svm), coin), { decimals: 6, supply: 7n,
    mintAuthority: await nativeSupplyAddress(coin) });

  const impostor = await chain(coin, { mintAuthority: good.operator.address });
  await assert.rejects(verifyCoin(reader(impostor.svm), coin), (error: unknown) =>
    error instanceof CoinMismatch && error.reason === "mint_authority");
  const freezable = await chain(coin, { freezeAuthority: good.operator.address });
  await assert.rejects(verifyCoin(reader(freezable.svm), coin), (error: unknown) =>
    error instanceof CoinMismatch && error.reason === "freeze_authority");
  const wrongDecimals = await chain(coin, { decimals: 9 });
  await assert.rejects(verifyCoin(reader(wrongDecimals.svm), coin), (error: unknown) =>
    error instanceof CoinMismatch && error.reason === "decimals");
  await assert.rejects(verifyCoin(async (key) => key === coin.currency ? reader(good.svm)(key) : null, coin),
    (error: unknown) => error instanceof CoinMismatch && error.reason === "mint_missing");
  // A currency account that the mining program does not own is not this coin.
  await assert.rejects(verifyCoin(async () => null, coin), (error: unknown) =>
    error instanceof CoinMismatch && error.reason === "currency");
  await assert.rejects(verifyCoin(reader(good.svm), { ...coin, miningProgram: good.operator.address }),
    (error: unknown) => error instanceof CoinMismatch && error.reason === "currency");
});

test("a player deposits into a game vault and the game pays out", async () => {
  const coin = COREMINE_DEVNET;
  const { svm, player, operator } = await chain(coin, { funded: toBaseUnits("10", coin.decimals) });
  const read = reader(svm);
  assert.equal(await playerBalance(read, coin, player.address), 10_000_000n);
  assert.equal(await playerBalance(read, coin, operator.address), 0n, "no token account reads as zero");

  // The vault belongs to the operator here; a game program's PDA works the same way.
  const vault = await gameVaultAddress(coin, operator.address);
  await send(svm, player, await depositInstructions({ coin, player, vaultOwner: operator.address,
    amount: toBaseUnits("2.5", coin.decimals) }));
  assert.equal(await playerBalance(read, coin, player.address), 7_500_000n);
  assert.equal(await playerBalance(read, coin, operator.address), 2_500_000n);
  assert.equal(vault, await playerTokenAccount(coin, operator.address));

  // A payout to a player who never held the coin creates their account first.
  const winner = await generateKeyPairSigner();
  await send(svm, operator, await payoutInstructions({ coin, vaultAuthority: operator, player: winner.address,
    amount: 1_000_000n, payer: operator }));
  assert.equal(await playerBalance(read, coin, winner.address), 1_000_000n);
  assert.equal(await playerBalance(read, coin, operator.address), 1_500_000n);

  // Depositing twice reuses the vault account (the create is idempotent).
  await send(svm, player, await depositInstructions({ coin, player, vaultOwner: operator.address, amount: 500_000n }));
  assert.equal(await playerBalance(read, coin, operator.address), 2_000_000n);

  // A vault owned by a program address (off curve) derives too.
  const [pda] = await getProgramDerivedAddress({ programAddress: coin.miningProgram, seeds: ["game-vault"] });
  assert.ok(await gameVaultAddress(coin, pda));
});

test("the kit refuses amounts the chain would reject before anything is signed", async () => {
  const coin = COREMINE_DEVNET;
  const player = await generateKeyPairSigner();
  await assert.rejects(depositInstructions({ coin, player, vaultOwner: player.address, amount: 0n }), RangeError);
  await assert.rejects(payoutInstructions({ coin, vaultAuthority: player, player: player.address,
    amount: 1n << 64n }), RangeError);
});

test("playerBalance refuses a token account of another mint at the player's address", async () => {
  const coin = COREMINE_DEVNET;
  const { svm, player } = await chain(coin, { funded: 5n });
  const other: CoremineCoin = { ...coin, mint: (await generateKeyPairSigner()).address };
  // The player's associated account for `other` is a different address, so it reads as empty.
  assert.equal(await playerBalance(reader(svm), other, player.address), 0n);
  const account = await playerTokenAccount(coin, player.address);
  const forged = async (key: Address) => key === await playerTokenAccount(other, player.address)
    ? reader(svm)(account) : null;
  await assert.rejects(playerBalance(forged, other, player.address), (error: unknown) =>
    error instanceof CoinMismatch && error.reason === "token_account");
});

test("worker control: a written config is private, start refuses bad inputs, stop with nothing running", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-game-kit-"));
  const configPath = join(directory, "worker.json");
  // The coin of this source tree's programs (devnet's on a release tag, placeholders on main).
  const local: CoremineCoin = { ...COREMINE_DEVNET, miningProgram: PROGRAM, gate: TOKEN_GATE };
  assert.equal(workerSupports(COREMINE_DEVNET), COREMINE_DEVNET.miningProgram === PROGRAM);
  if (!workerSupports(COREMINE_DEVNET))
    await assert.rejects(writeWorkerConfig(join(directory, "devnet.json"), { coin: COREMINE_DEVNET,
      rpcUrls: ["https://rpc-a.invalid", "https://rpc-b.invalid"], keypairPath: "id.json",
      recipient: COREMINE_DEVNET.mint, deploymentManifest: "d.json", minerExecutable: "m", stateRoot: "s" }),
    /v1.1.0-devnet/);
  await writeWorkerConfig(configPath, { coin: local,
    rpcUrls: ["https://rpc-a.invalid", "https://rpc-b.invalid"], keypairPath: "id.json",
    recipient: "81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn" as Address, deploymentManifest: "deployment.json",
    minerExecutable: "perp-miner", stateRoot: "state" });
  assert.equal((await stat(configPath)).mode & 0o077, 0);
  const written = JSON.parse(await readFile(configPath, "utf8"));
  assert.equal(written.currency, COREMINE_DEVNET.currency);
  assert.equal(written.budget.maximumPriorityMicroLamports, "0");

  // No keypair file: the worker refuses in preflight, before any request or signature.
  const started = await runWorker(configPath);
  assert.equal(started.exitCode, 2);
  assert.equal(started.output.status, "refused");
  // The detached child refuses the same way and writes its JSON line to the log.
  const logPath = join(directory, "worker.log");
  const { pid } = await spawnWorker(configPath, logPath);
  assert.ok(pid > 0);
  for (let waited = 0; waited < 30_000 && !(await readFile(logPath, "utf8")).includes("\n"); waited += 100)
    await new Promise((done) => setTimeout(done, 100));
  assert.equal(JSON.parse((await readFile(logPath, "utf8")).trim()).status, "refused");
  const status = await workerStatus(configPath);
  assert.equal(status.output.status, "refused");
  const stopped = await stopWorker(configPath);
  assert.deepEqual([stopped.exitCode, stopped.output.reason], [0, "not_running"]);
  await assert.rejects(writeWorkerConfig(join(directory, "bad.json"), { coin: local,
    rpcUrls: ["https://same.invalid", "https://same.invalid"], keypairPath: "id.json",
    recipient: COREMINE_DEVNET.mint, deploymentManifest: "d.json", minerExecutable: "m", stateRoot: "s" }), RangeError);
});

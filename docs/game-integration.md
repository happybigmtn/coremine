# Using the Coremine coin in a Solana game

This guide is for a game (a casino game, for example) that accepts and pays out the
Coremine coin. All games share **one** coin: one SPL mint whose supply only the Coremine
programs can create, by mining. A game never mints. It moves existing coins between
players and its own vault, as it would with any SPL token.

The TypeScript helpers are in `solana/client/game-kit.ts`. The tests in
`solana/tests/game-kit.test.ts` run them against LiteSVM.

## 1. The coin on devnet

| What | Value |
| --- | --- |
| Release | tag `v1.1.0-devnet`: coin **r3**, created by the coordinator with `solana/tools/devnet-r3.sh` |
| Mint | `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` (symbol CMR3) |
| Token program | classic SPL Token, `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Decimals | 6 (1 CMR3 = 1,000,000 base units) |
| Mint authority | the Gate's supply PDA `53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p` (`["native-supply", currency]` under the Gate) |
| Freeze authority | none |
| Mining program | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` |
| Gate | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` |
| Currency account | `GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT` |
| Team wallet (50% of supply) | `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`, whose token account is `27CRZ5N4ZZSJ5WrPhRHSaajp3EY5NJwmMf24Xcrz9uCz` |

The same values are in `solana/deployments/devnet.json` and in the `COREMINE_DEVNET` and
`COREMINE_DEVNET_TEAM_ALLOCATION` constants. Read them from there; do not copy them into
game code.

The currency and mint addresses are PDAs of the founder, the identity and the genesis, so
they are known before creation. Until the coordinator runs `devnet-r3.sh`, `verifyCoin`
refuses with `currency` (the account does not exist yet). The first devnet coin, r2 (mint
`81ocvU88…`, CMDEV), stays on chain as history in `COREMINE_DEVNET_R2`. It is not the
games' coin.

### Supply: 50% team allocation, 50% public mining

The total supply is the mined lifetime plus the airdrop ceiling:
- **Mined lifetime:** 6,999,999.9545 CMR3 in all, mined by the public over 76 halving eras
  at 1,000 CMR3 per epoch in the first era. This schedule is unchanged from r2.
- **Team allocation:** 6,999,999.9545 CMR3, the same amount.
- **Total supply ceiling:** 13,999,999.909 CMR3.

How the team allocation is issued:
- It is one Merkle leaf in the Gate's creation-time allocation, so the root is that leaf. It
  pays the whole ceiling to the team wallet.
- The coordinator claims it right after creation. Anyone may pay for the claim, but the
  coins go only to the team wallet's token account, and only once.
- It never expires.
- The team spends it at its discretion.

What a game can rely on:

- **Nobody can freeze or seize a player's coins.** The mint has no freeze authority, and
  token accounts belong to their owners.
- **Nobody outside the programs can mint.** The only mint authority is a PDA of the Gate.
  The Gate mints only when the mining program signs, and only within two limits: the team
  allocation (once) and the mining schedule.
- **After the team claim, supply grows only through mining:** at most one epoch budget
  (1,000 CMR3 on devnet, halving each era) per epoch. It is split equally among the miners
  who proved that epoch. The Gate's own clock ceiling is anchored at the currency's creation,
  so even a faulty mining program cannot mint ahead of the schedule.

What a game must **not** assume on devnet:

- **The team controls half the supply.** Whoever holds the team wallet's key holds half of
  all coins that can ever exist. For years they also hold most of the coins in circulation:
  after the first era (about 36 days at 900-second epochs, 3,500 epochs), mining has issued
  3,500,000 CMR3 against the team's 6,999,999.9545. They can sell, lend or give coins away
  at any time, which moves the coin's price and the coins available to players. Tell your
  players this. For mainnet, the team wallet should be a multisig with named signers and a
  published policy.
- **The programs are upgradeable.** The upgrade authority, `F3nmZ6pB...`, can change what
  the programs do. That includes minting, by way of the mining program. The programs become
  trustworthy in this respect only once the authority is set to none (finalized) after an
  audit. That is a mainnet step (`docs/solana-production-gaps.md`).
- **The devnet coin has no value.** It uses the RSA-2048 challenge modulus (see the README's
  trust warning), and the programs have not been audited.
- **Wallets show it without a name.** The mint has no Metaplex metadata. Show the symbol
  from `COREMINE_DEVNET.symbol` in your own UI.

Check the mint once at startup:

```ts
import { createSolanaRpc } from "@solana/kit";
import { COREMINE_DEVNET, rpcAccountReader, verifyCoin } from "./solana/client/game-kit.js";

const read = rpcAccountReader(createSolanaRpc(process.env.RPC_URL!)); // finalized reads
await verifyCoin(read, COREMINE_DEVNET); // throws CoinMismatch (reason: currency, mint_authority, decimals, ...)
```

`node --import tsx solana/tools/coin-check.ts [--rpc <url>] [--owner <address>] [--coin r3|r2]`
runs the same check from the shell. It is read-only.

## 2. Amounts

Keep every amount as a `bigint` of base units. Convert only at the UI edge:

```ts
import { toBaseUnits, formatBaseUnits } from "./solana/client/game-kit.js";
toBaseUnits("2.5", 6);          // 2_500_000n; refuses "1e3", "-1", 7+ decimals and > u64
formatBaseUnits(333_333_333n, 6); // "333.333333"
```

## 3. Balances

```ts
const units = await playerBalance(read, COREMINE_DEVNET, playerWallet); // 0n when the player has no account
```

This reads the player's associated token account (ATA). If the account at that address is
not a token account of this mint owned by that player, the call throws `CoinMismatch`
(`token_account`).

## 4. The game vault

A game holds players' stakes in a **vault**: the associated token account of the vault
owner for this mint. `gameVaultAddress(coin, vaultOwner)` derives it. There are two kinds
of vault owner.

1. **An operator wallet**: a keypair your server holds. It is simple, and payouts are a
   plain transfer that the operator signs (`payoutInstructions`). Whoever holds the key can
   spend the whole vault. Use it for prototypes and keep the balance small.
2. **A PDA of your game program** (recommended). Only your program can move the vault's
   coins, so the payout rules live on chain. Deposits are the same transfer. Payouts happen
   inside your program, as a `transfer_checked` CPI signed with the PDA's seeds:

   ```rust
   // Anchor: pay `amount` from the program-owned vault to the player's ATA.
   let seeds: &[&[u8]] = &[b"vault", game.key().as_ref(), &[game.vault_bump]];
   token_interface::transfer_checked(
       CpiContext::new_with_signer(token_program.to_account_info(), TransferChecked {
           from: vault.to_account_info(), mint: mint.to_account_info(),
           to: player_ata.to_account_info(), authority: vault_authority.to_account_info(),
       }, &[seeds]),
       amount, mint.decimals)?;
   ```

   Constrain `mint` to the Coremine mint address, and `token_program` to the classic token
   program, in your accounts struct. A game program that accepts any mint would accept
   worthless look-alike tokens.

Deposit (the player signs):

```ts
const instructions = await depositInstructions({ coin: COREMINE_DEVNET, player: playerSigner,
  vaultOwner: gameVaultOwner, amount: toBaseUnits("10", 6) });
// Add them to your transaction message; the player signs and pays (or pass `payer`).
```

The first instruction creates the vault account idempotently. The second is a
`TransferChecked`, so the token program rejects a wrong mint or a wrong decimals count.

Payout from an operator vault (the operator signs):

```ts
const instructions = await payoutInstructions({ coin: COREMINE_DEVNET, vaultAuthority: operatorSigner,
  player: winnerWallet, amount: 1_000_000n });
```

This creates the winner's account if they never held the coin. The operator pays its rent,
about 0.002 SOL.

### Crediting deposits

- Credit a bet only once its deposit transaction is **finalized**. A confirmed transaction
  can still be rolled back.
- Identify deposits by transaction signature, and store each signature once, so that a
  replayed notification cannot credit a deposit twice.
- Where you can, use a game program instruction that moves the stake and records the bet
  in the same transaction. That is better than watching an operator vault for transfers.

## 5. Mining the coin (optional)

A game operator can mine too. The worker mints the operator's share of each epoch to a
recipient address. The worker never needs that address's key.

```ts
import { writeWorkerConfig, spawnWorker, workerStatus, stopWorker, COREMINE_DEVNET } from "./solana/client/game-kit.js";

await writeWorkerConfig("miner/worker.json", { coin: COREMINE_DEVNET,
  rpcUrls: ["https://<provider-a>", "https://<provider-b>"], // two operators, ideally keyed
  keypairPath: "id.json",             // fee payer, mode 0600, a few days of fees and rent
  recipient: treasuryWallet,          // rewards go here
  deploymentManifest: "../solana/deployments/devnet-manifest.json", // program pins (see below)
  minerExecutable: "../perp_miner/build/perp-miner", stateRoot: "state" });
await spawnWorker("miner/worker.json", "miner/worker.log"); // detached; survives your process
(await workerStatus("miner/worker.json")).output;           // epochs, totals, budget left
await stopWorker("miner/worker.json");                      // stops between steps
```

Things to know before you start the worker:

- **Mine from the release tag, not `main`.** The worker builds every instruction for the
  program IDs in its source tree's IDLs. `main` carries placeholder IDs, and the release tag
  `v1.1.0-devnet` carries the devnet ones. `writeWorkerConfig` refuses a coin whose programs
  the tree was not built for. Reading balances and building deposits and payouts work from
  any checkout.

- **Use the matching manifest.** The worker refuses to sign unless the programs on chain
  match the pins in the deployment manifest. For r3 that is
  `solana/deployments/devnet-manifest.json`. `devnet-r3.sh manifest` writes it after the
  upgrade and creation, and the worker's own admission must accept it on both endpoints
  first. The r2 pins (`devnet-r2-manifest.json`) stop matching once the programs are
  upgraded. After any program upgrade, the deployer must publish a new manifest.
- **Use the CLI if you prefer.** It is equivalent:
  `node --import tsx solana/client/worker.ts start|resume|status|stop --config <file>`.
  `solana/deploy/coremine-worker.service` is a hardened systemd unit for it.
- **Build the miner first:** `make -C perp_miner`.
- **Expect to mine every other epoch on public RPC.** One proof upload there takes longer
  than one work window (`docs/solana-production-gaps.md` §7).

## 6. Checklist before real money

- [ ] The coin is a mainnet deployment with a modulus whose factors nobody knows. Its
      programs have been audited and finalized (upgrade authority none).
- [ ] Your game program pins the mint address and the token program, and pays out only by
      PDA-signed CPI.
- [ ] Deposits are credited at finalized commitment and only once per signature.
- [ ] Two independent, keyed RPC providers are in use.
- [ ] `verifyCoin` runs at startup, and an alert fires if it fails.

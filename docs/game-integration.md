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
| Release | tag `v1.0.0-devnet` (programs as deployed at `solana-devnet-r2`) |
| Mint | `81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn` |
| Token program | classic SPL Token, `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Decimals | 6 (1 CMDEV = 1,000,000 base units) |
| Mint authority | the Gate's supply PDA `SP111Z12RHn6JidwYvzXrtW39kUsVxSNquWFJMC9rv1` (`["native-supply", currency]` under the Gate) |
| Freeze authority | none |
| Mining program | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` |
| Gate | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` |
| Currency account | `DXk9VqY689srKkEAKDje1HkH8JTZVYszLA8qunNXZZoF` |

The same values are in `solana/deployments/devnet.json` and in the `COREMINE_DEVNET`
constant. Read them from there; do not copy them into game code.

What a game can rely on:

- **Nobody can freeze or seize a player's coins.** The mint has no freeze authority, and
  token accounts belong to their owners.
- **Nobody outside the programs can mint.** The only mint authority is a PDA of the Gate.
  The Gate mints only when the mining program signs, and only up to the supply schedule.
- **Supply grows only through mining:** at most one epoch budget (1,000 CMDEV on devnet,
  halving each era) per epoch. It is split equally among the miners who proved that epoch.

What a game must **not** assume on devnet:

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

`node --import tsx solana/tools/coin-check.ts [--rpc <url>] [--owner <address>]` runs the
same check from the shell. It is read-only.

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
  `v1.0.0-devnet` carries the devnet ones. `writeWorkerConfig` refuses a coin whose programs
  the tree was not built for. Reading balances and building deposits and payouts work from
  any checkout.

- **Use the matching manifest.** The worker refuses to sign unless the programs on chain
  match the pins in the deployment manifest. For devnet, use
  `solana/deployments/devnet-manifest.json`. It pins the release `solana-devnet-r2`. The
  mining pin is `codeSha256` `0e0f0f9a…`, the program-data code: the r2 ELF (SHA-256
  `f869c1dd…`, 672,000 bytes) zero-padded to the 682,456-byte allocation, deployed in slot
  513,280,579. The Gate's pin is `474cdff0…`. It was written read-only by `tools/deployment-manifest.ts` on 2026-10-22, and
  the worker's own admission accepted it on both devnet endpoints. The manifest in
  `evidence/solana/devnet-20261020/` pins the first devnet build, so the worker refuses it.
  After any program upgrade, the deployer must publish a new manifest.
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

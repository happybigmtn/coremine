# Using CORE in a Solana game

This guide is for a game (a casino game, for example) that accepts and pays out
**CORE**, the coin launched with Coremine. All games share **one** coin: one SPL mint whose
supply only the Coremine programs can create, by mining. A game never mints. It moves existing coins between
players and its own vault, as it would with any SPL token.

The TypeScript helpers are in `solana/client/game-kit.ts`. The tests in
`solana/tests/game-kit.test.ts` run them against LiteSVM.

## 1. CORE on devnet

| What | Value |
| --- | --- |
| Release | tag `v1.1.0-devnet`: CORE is coin **r3**, created by the coordinator with `solana/tools/devnet-r3.sh` |
| Mint | `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` (on-chain symbol `CMR3`) |
| Token program | classic SPL Token, `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Decimals | 6 (1 CORE = 1,000,000 base units) |
| Mint authority | the Gate's supply PDA `53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p` (`["native-supply", currency]` under the Gate) |
| Freeze authority | none |
| Mining program | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` |
| Gate | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` |
| Currency account | `GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT` |
| Team wallet (50% of supply, devnet r3 test profile) | `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`, whose token account is `27CRZ5N4ZZSJ5WrPhRHSaajp3EY5NJwmMf24Xcrz9uCz` |

The same values are in `solana/deployments/devnet.json` and in the `COREMINE_DEVNET` and
`COREMINE_DEVNET_TEAM_ALLOCATION` constants. Read them from there; do not copy them into
game code.

The currency and mint addresses are PDAs of the founder, the identity and the genesis. r3 has
been live since 2026-10-22, and `verifyCoin` admits it. The first devnet coin, r2 (mint
`81ocvU88…`, CMDEV), stays on chain as history in `COREMINE_DEVNET_R2`. It is not CORE.

### Supply: 50% team allocation, 50% public mining (devnet r3)

This is the devnet r3 test profile (50/50), not the final allocation. The final (mainnet)
allocation is 15% team and 35% investors, both vesting in proportion to public emission (when
X% of the public 50% is mined, X% of each is vested; nothing minted at creation), and 50%
public mining. Do not hardcode the devnet split in a game.

The total supply is the mined lifetime plus the airdrop ceiling:
- **Mined lifetime:** 6,999,999.9545 CORE in all, mined by the public over 76 halving eras
  at 1,000 CORE per epoch in the first era. This schedule is unchanged from r2.
- **Team allocation:** 6,999,999.9545 CORE, the same amount.
- **Total supply ceiling:** 13,999,999.909 CORE.

How the team allocation is issued:
- It is one Merkle leaf in the Gate's creation-time allocation, so the root is that leaf. It
  pays the whole ceiling to the team wallet.
- The coordinator claims it right after creation. Anyone may pay for the claim, but the
  coins go only to the team wallet's token account, and only once.
- It never expires.
- The team spends it at its discretion.

What a game can rely on:

- **Nobody can freeze or seize a player's CORE.** The mint has no freeze authority, and
  token accounts belong to their owners.
- **Nobody outside the programs can mint.** The only mint authority is a PDA of the Gate.
  The Gate mints only when the mining program signs, and only within two limits: the team
  allocation (once) and the mining schedule.
- **After the team claim, supply grows only through mining:** at most one epoch budget
  (1,000 CORE on devnet, halving each era) per epoch. It is split equally among the miners
  who proved that epoch. The Gate's own clock ceiling is anchored at the currency's creation,
  so even a faulty mining program cannot mint ahead of the schedule.

What a game must **not** assume on devnet:

- **The team controls half the supply.** Whoever holds the team wallet's key holds half of
  all CORE that can ever exist. For years they also hold most of the CORE in circulation:
  after the first era (about 36 days at 900-second epochs, 3,500 epochs), mining has issued
  3,500,000 CORE against the team's 6,999,999.9545. They can sell, lend or give CORE away
  at any time, which moves its price and the CORE available to players. Tell your
  players this. For mainnet, the team wallet should be a multisig with named signers and a
  published policy.
- **The programs are upgradeable.** The upgrade authority, `F3nmZ6pB...`, can change what
  the programs do. That includes minting, by way of the mining program. The programs become
  trustworthy in this respect only once the authority is set to none (finalized) after an
  audit. That is a mainnet step (`docs/solana-production-gaps.md`).
- **Devnet CORE has no value.** It uses the RSA-2048 challenge modulus (see the README's
  trust warning), and the programs have not been audited.
- **Wallets show it without a name.** The mint has no Metaplex metadata. Show the name CORE
  in your own UI. The kit's `COREMINE_DEVNET.symbol` is the devnet on-chain code `CMR3`, not
  the display name.

Check the mint once at startup. Every TypeScript sample on this page is a region of
[`solana/examples/game-kit-example.ts`](../solana/examples/game-kit-example.ts), which
`tests/game-kit-example.test.ts` runs against LiteSVM.

<!-- sample: solana/examples/game-kit-example.ts#reader -->
```ts
const read = rpcAccountReader(createSolanaRpc(rpcUrl)); // reads at finalized commitment
```

<!-- sample: solana/examples/game-kit-example.ts#check -->
```ts
// At startup: refuse to run against a mint that is not CORE.
const { decimals, supply } = await verifyCoin(read, coin); // throws CoinMismatch
console.log(`${coin.symbol}: ${formatBaseUnits(supply, decimals)} in existence`);
```

`node --import tsx solana/tools/coin-check.ts [--rpc <url>] [--owner <address>] [--coin r3|r2]`
runs the same check from the shell. It is read-only.

## 2. Amounts

Keep every amount as a `bigint` of base units. Convert only at the UI edge:

<!-- sample: solana/examples/game-kit-example.ts#amounts -->
```ts
const stake = toBaseUnits("2.5", 6);       // 2_500_000n; refuses "1e3", "-1", 7+ decimals
const shown = formatBaseUnits(333_333_333n, 6); // "333.333333"
```

## 3. Balances

<!-- sample: solana/examples/game-kit-example.ts#balance -->
```ts
const units = await playerBalance(read, coin, player); // 0n when the player has no account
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
   inside your program, as a `transfer_checked` CPI from the vault to the player's
   associated token account. The vault authority is your PDA, signed with its seeds, and the
   decimals come from the mint, so the token program rejects a wrong mint or a wrong scale.

   Constrain `mint` to the CORE mint address, and `token_program` to the classic token
   program, in your accounts struct. A game program that accepts any mint would accept
   worthless look-alike tokens.

Deposit (the player signs):

<!-- sample: solana/examples/game-kit-example.ts#deposit -->
```ts
// The player stakes 2.5 coins into the game's vault (the vault owner's token account).
const instructions = await depositInstructions({ coin, player, vaultOwner,
  amount: toBaseUnits("2.5", coin.decimals) });
await send(player, instructions); // the player signs and pays
```

The first instruction creates the vault account idempotently. The second is a
`TransferChecked`, so the token program rejects a wrong mint or a wrong decimals count.

Payout from an operator vault (the operator signs):

<!-- sample: solana/examples/game-kit-example.ts#payout -->
```ts
// An operator-held vault pays 1 coin to a winner, creating their token account if needed.
const instructions = await payoutInstructions({ coin, vaultAuthority: operator, player: winner,
  amount: toBaseUnits("1", coin.decimals) });
await send(operator, instructions);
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

## 5. Mining CORE (optional)

A game operator can mine too. The worker mints the operator's share of each epoch to a
recipient address. The worker never needs that address's key.

<!-- sample: solana/examples/game-kit-example.ts#mine -->
```ts
await writeWorkerConfig(`${directory}/worker.json`, { coin,
  rpcUrls: ["https://api.devnet.solana.com", "https://devnet.rpcpool.com"],
  keypairPath: "id.json",                  // the fee payer, mode 0600
  recipient,                               // rewards go here; its key is never needed
  deploymentManifest: "../solana/deployments/devnet-manifest.json",
  minerExecutable: "../perp_miner/build/perp-miner", stateRoot: "state" });
await spawnWorker(`${directory}/worker.json`, `${directory}/worker.log`); // detached
const { output } = await workerStatus(`${directory}/worker.json`);      // epochs, totals, budget
await stopWorker(`${directory}/worker.json`);                           // stops between steps
```

Things to know before you start the worker:

- **Use source built for the devnet IDs.** The worker builds every instruction for the program IDs
  in its source tree's IDLs. Current source and `solana/deployments/devnet.json` name Mine
  `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate
  `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`. Read-only queries proved those devnet programs
  executable with founder upgrade authority, but not that their exact binary matches this source.
  `writeWorkerConfig` still refuses a coin whose programs the tree was not built for.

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

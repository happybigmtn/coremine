# Bridge options for one Coremine currency across EVM and Solana

Date of every reading and measurement: 2026-10-19 (UTC). Status: research for the owner, written for ticket 13 (`../issues/13-share-one-currency-across-evm-and-solana.md`). It sets out the options and their consequences and ends with the decision the owner must make. It chooses nothing and implements nothing.

The requirement, from the ticket and the owner's 2026-10-16 decision (PRRP repository, `docs/specs/prrp-decisions.md`, "Coremine native currencies and shared currency"): a coin minted on either chain family is the same currency, transferable between them with explicit unit conversion that refuses rather than truncates. The shared mode "must conserve one global supply across EVM and Solana, with authenticated messages, domain binding, replay prevention and documented bridge trust/failure/recovery rules. Native deployments must function without any bridge."

Labels on facts: **[C]** read in this repository at `5d70547`; **[D]** read in the bridge's official documentation on 2026-10-19; **[S]** read in the bridge's official source on its main branch on 2026-10-19; **[M]** measured by a read-only public RPC call on 2026-10-19; **[P]** carried over from the EVM-only bridge study of 2026-10-12 in the PRRP repository (`docs/research/perp-expansion/launch/coremine-bridging.md`), which labels its own sources and was not re-measured here; **[I]** inferred by the author from the facts cited beside it. Nothing was signed, deployed or sent.

Terms:

- **Family token**: the currency's token on one chain family: `CoreToken` on the EVM chain, the gate-controlled SPL mint on Solana.
- **Escrow**: a contract or program account that holds family tokens while their counterpart is in use on the other family.
- **Bridge minter**: a party other than the mine that can create family tokens on receipt of a message.
- **Verifier set**: the parties whose signatures or attestations make one side accept a message from the other.
- **Carried precision**: the number of decimals a bridge's message keeps for an amount.

## 1. Summary

1. **No stock bridge can join the two existing native deployments into one currency without a new contract on at least one side.** `CoreToken` creates coins for one immutable `creator` only and has no owner, role or `getCCIPAdmin()` [C]. The Solana mint's authority is the gate's supply PDA, and the gate has no instruction that changes the authority or mints for anyone but the mine [C]. Every bridge examined either needs mint authority (burn-and-mint) or holds an escrow (lock-and-release); with neither side able to grant mint authority, only escrows on both sides remain. LayerZero's documentation forbids that arrangement, and under the other bridges every transfer then depends on liquidity in the destination escrow (section 4.2). So the shared mode is a new deployment mode with its own token code, as the owner's 2026-10-16 decision already allows ("a separate shared-currency mode") [I].
2. **The supply architecture is the decision that matters first; the vendor is second.** Four shapes are possible (section 4): one family is the only miner (hub and spoke), escrows on both sides, burn-and-mint with a stock bridge holding mint power, or the project's own token endpoints over a bridge's messaging layer. Only the last two let coins be mined on both families and move freely. Only the last keeps the gate's and the token's supply limits in force for bridged coins.
3. **"Conserved" also needs a schedule decision.** Today each native deployment has its own full emission schedule: the PRRP example's Solana schedule and EVM schedule each allow about 291.7 million mined coins [C]. One currency either adds the two schedules (twice the coins of one) or splits one schedule between the families. Nothing in the bridge decides this.
4. **Five bridges reach both EVM chains and Solana mainnet**: Wormhole Native Token Transfers (NTT), LayerZero OFT, Chainlink CCIP, Hyperlane warp routes and Axelar's Interchain Token Service (Axelar's Solana integration went live on 2026-06-03) [D]. Whether each has a live lane between Solana and a particular EVM chain such as HyperEVM was not checked; all five have contracts on HyperEVM [P], and Wormhole calls its HyperEVM integration experimental [P].
5. **On Solana every stock burn-and-mint program mints directly through the SPL Token program**, with the mint authority set to its own PDA or to an SPL multisig that contains it: NTT requires a 1-of-N multisig containing its token-authority PDA [S]; LayerZero's OFT uses "a 1 of N Multisig ... The OFT Store is always required as a signer" [D]; CCIP's burn-mint pool requires its signer PDA to appear exactly M times in an M-of-N multisig [D]; Hyperlane's synthetic route creates a new mint of its own [D]. None of these mints passes through Coremine's gate, so the gate's clock ceiling and lifetime counter would not bound bridge-created coins [I].
6. **Only Wormhole NTT refuses an inexact amount by itself.** NTT carries at most 8 decimals and its EVM manager reverts with `TransferAmountHasDust` when the amount does not survive the round trip [S]. LayerZero removes dust and leaves it with the sender (6 shared decimals by default) [D]. CCIP rounds toward the destination's decimals, and its documentation says "tokens burned/locked exceed tokens released" [D]. Axelar's hub divides and drops the remainder [S]. Hyperlane scales by configuration; its rounding was not established. Under every bridge except NTT, the refusal the ticket requires must be enforced by Coremine's own client or token endpoint before the bridge sees the amount [I].
7. **Trust is a verifier set in every realistic option.** No light client or zero-knowledge proof of Solana consensus is usable from an EVM chain today, and none of HyperEVM's consensus is usable from Solana (section 5.6). The verifier sets range from Wormhole's 13 of 19 guardians [P] to verifier networks the deployer chooses (LayerZero, Hyperlane) to Chainlink's and Axelar's own networks.
8. **Messaging costs are cents to tens of cents per transfer; Solana programs cost rent.** CCIP lists a network fee of 0.35 USD for a token transfer from a non-Ethereum chain to Solana and 0.25 USD the other way to a non-Ethereum EVM chain [D]. Deploying a self-owned Solana program locks 5.08 SOL of rent per megabyte of program data [M]. Section 7.

## 2. What the shared currency must satisfy

From the ticket, the spec (`../spec.md`, Out of Scope and Implementation Decisions) and the owner's decision cited above:

| Requirement | Source | What it rules out |
|---|---|---|
| One global supply, conserved | Owner, 2026-10-16 | Any arrangement in which a message, a bridge fault or rounding can create coins without destroying or locking their counterpart |
| Mined on either family | Ticket 13 | A design where only one family mines and the other only holds representations (section 4.1) |
| Authenticated messages, domain binding, replay prevention | Owner, 2026-10-16 | Unauthenticated relays; messages not bound to the deployment identity, chain and program; reusable messages |
| Documented trust, failure and recovery rules | Owner, 2026-10-16 | Adopting a bridge without stating who can stop, forge or repair it |
| Native deployments work without any bridge | Owner, 2026-10-16 | Changing the independent native deployments; the shared mode is separate |
| Conversion refuses inexact amounts, with tests | Ticket 13 | Silent truncation, dust burned in transit, rounding that releases less than was locked |

## 3. What the existing code fixes

Read at `5d70547` [C]:

| Fact | Where | Consequence for a bridge |
|---|---|---|
| `CoreToken` has one `creator`, immutable; `mint` refuses any other caller and keeps `minedTotal` within a clock-derived ceiling | `contracts/perp/src/core/CoreToken.sol`, lines 61 and 152 to 172 | No bridge can be a minter of the existing EVM token. A bridge on the EVM side of the native token can only be an escrow |
| No owner, role, `owner()` or `getCCIPAdmin()` | the same file | Bridges that register a token through its issuer (CCIP) cannot be self-served |
| `burn(uint256)` destroys the caller's own coins; `permit` (EIP-2612) | lines 196 to 210 | A burn-and-mint bridge on EVM needs a burn it can call for the sender, or a transfer to it followed by its own burn; `permit` lets a relayer move a holder's coins on the holder's signature |
| 18 decimals | `configurations/*.json`, `"decimals": 18` | Conversion to Solana units divides by `10^(18 - d)` |
| The Solana mint's authority is the gate's supply PDA (`native-supply`, currency); the mint is created with no freeze authority | `solana/programs/token-gate/src/instructions.rs`, lines 180 and 196 | A stock Solana bridge cannot be given mint authority over this mint: the gate has no authority setter and is the only signer for that PDA |
| `mint_mined` requires the mine's currency PDA as signer, checks the gate's clock ceiling and lifetime, and checks the exact supply and balance deltas | the same file, lines 112 to 161 | Bridge-created coins on Solana would need a new gate instruction to be counted and bounded |
| Solana amounts are u64 minor units; decimals are chosen per deployment; the PRRP Solana example uses 6 decimals, a 76-era mining ceiling of 291,666,666,602,500 minor units and a combined ceiling of 307,017,543,795,482 | `docs/native-solana.md`, "Units and immutable configuration" | Every amount that can reach Solana must fit u64 at the chosen decimals (section 6) |
| The schedule on both sides is computed from the chain's clock, not from epochs mined | `CoreToken.minedCeiling`; gate `mined_ceiling` | Each side can compute the other side's greatest possible mined supply at any time, without a message (section 4.3) |
| Independent deployments have independent supplies; the EVM kit "supplies no shared-currency mint authority or bridge substitute" | `docs/native-solana.md` line 8; `docs/native-evm.md` lines 75 to 77 | The shared mode is new work on both sides |

## 4. Supply architectures

The bridge vendor fixes the verifier set and the message format. The supply architecture fixes whether the currency is one currency at all. There are four.

### 4.1 Hub and spoke: one family mines

One family (say EVM) is the home. Its native token is locked in an escrow there, and the other family holds a bridge-minted representation. This is the arrangement of PRRP's ADR 0024 [P] and of Wormhole NTT's "hub-and-spoke" mode, in which "the token supply remains controlled by the hub chain, no changes to the minting authority are required" [D].

It fails the ticket. If the spoke family also mined, coins mined there could be sent to the hub and released from an escrow that holds only what others sent out, so the escrow could be emptied by coins it never received [I]. NTT's own "Global Accountant ensures the amount burned and transferred on chains never exceeds the amount of tokens minted" [D], which is exactly the check spoke mining would trip. So in this shape the spoke does not mine, and "a coin minted on either chain family" does not hold.

### 4.2 Escrows on both sides

Both native tokens stay as they are. Each side gets an escrow; a transfer locks on one side and releases from the other side's escrow. No token code changes [I].

It conserves supply trivially (each family keeps its own ceiling) and a bridge compromise can take at most what is in the two escrows [I]. But a transfer can be released only while the destination's escrow holds enough, and on day one both escrows are empty. LayerZero's documentation forbids it outright: "You can only have ONE LockUnlock deployment in your entire omnichain mesh", because otherwise "messages are successfully sent requesting redemption [but] the lockbox doesn't have sufficient supply to fulfill them", a "run on the bank" [D, https://docs.layerzero.network/crosschain/issue-asset/overview.md]. CCIP's lock-release pools and Hyperlane collateral routes can be configured on both ends, but then a transfer's success depends on liquidity someone else provides [D, I]. This is two currencies and a swap pool, not one currency [I].

### 4.3 Burn and mint, with a stock bridge holding mint power

A shared-mode deployment on each family gives a bridge the power to create and destroy that family's token. A transfer burns on the source and mints on the destination. Both families mine.

What it requires:

- **EVM**: a shared-mode variant of `CoreToken` with a second minter, the bridge's manager or pool, separate from the mine's `creator`, and a burn the bridge can perform. The mine's path and `minedTotal` stay as they are; bridge mints are counted separately [I].
- **Solana**: a shared-mode gate whose mint authority is an SPL multisig acceptable to the bridge: NTT's release path accepts a multisig only when `m == 1` and its signers contain NTT's token-authority PDA [S, `solana/programs/example-native-token-transfers/src/instructions/release_inbound.rs` at `15d54ec`]; LayerZero requires a 1-of-N multisig with the OFT Store as a signer [D]; CCIP requires the pool signer to appear exactly M times with M at most N/2 [D]. The gate's own `mint_mined` constraint `mint::authority=supply` would have to change to sign through that multisig [C, I].

What it costs in safety: whoever controls the bridge can create coins on either family without limit, because the stock Solana programs mint directly and the stock EVM managers call the token's mint directly [S, D, I]. The bridges' own brakes are owner-set rate limits (NTT, CCIP) [D] and, for NTT, the optional Global Accountant run by the guardians [P]. The gate's clock ceiling would bound the mine's coins only.

A brake the project could add on the EVM side, because it writes the shared-mode token: cap the net coins the bridge has created on this chain (created less destroyed) by the other family's greatest possible supply at the current time, which the token can compute from its own clock and the other family's fixed schedule (section 3). A forged message could then create at most what the other family could ever have mined by now [I]. With a stock Solana program the same cap cannot be enforced on Solana, because the bridge mints there without asking the gate [I]. Clock skew between the chains needs a margin; that was not studied.

### 4.4 The project's own token endpoints over a messaging layer

The project writes both ends: a shared-mode `CoreToken` module on EVM and a gate instruction on Solana that each create coins only on a verified message from the other side, through a messaging layer used only for authentication (Wormhole's core contract and VAAs, LayerZero's endpoint, Hyperlane's mailbox, Axelar's gateway or CCIP's arbitrary messages) [I]. Coremine's code, not the bridge's, then:

- refuses inexact amounts on both sides, so the ticket's rule holds whatever the bridge's carried precision;
- keeps every coin creation inside the gate and the token, with the clock-derived cap of section 4.3 on both families;
- binds each message to the deployment identity, chain, program and a sequence number, and consumes it once (the owner's domain-binding and replay requirements);
- can be deployed without an owner, as `CoreToken` is.

It costs the most code and needs independent review, and the messaging layer's verifier set remains trusted for authenticity [I]. Wormhole NTT is the closest stock code to this shape, and its Solana program is open source and deployed by the project itself [D], so a fork of NTT whose release instruction calls the gate is one route to it [I]. Axelar's Solana ITS already calls an application program by CPI after minting or unlocking ("calls your program's `execute_with_interchain_token` instruction via CPI") [D], but that is after the mint, not instead of it.

### 4.5 The four side by side

| | 4.1 Hub and spoke | 4.2 Escrows on both sides | 4.3 Stock burn and mint | 4.4 Own endpoints |
|---|---|---|---|---|
| Both families mine | No | Yes | Yes | Yes |
| Coins move whenever sent | Yes | Only while the destination escrow holds enough | Yes | Yes |
| Changes to `CoreToken` | None (EVM home) or a spoke token | None | Shared-mode variant with a bridge minter | Shared-mode variant with a message-verifying mint and burn |
| Changes to the Solana programs | A spoke mint the bridge controls | None | Gate signs through an SPL multisig shared with the bridge | New gate instruction that mints and burns on verified messages |
| What a forged message can do | Empty the hub escrow; create spoke coins | Empty either escrow | Create coins on either family, bounded only by rate limits (and on EVM by a clock cap if added) | Create coins up to the clock cap on each family |
| Exact-conversion refusal | Bridge-dependent | Bridge-dependent | Bridge-dependent; only NTT refuses itself | Enforced by Coremine |
| Satisfies ticket 13 | No | Not as "one currency" | Yes | Yes |

## 5. The bridges that reach both families

### 5.1 Wormhole Native Token Transfers (NTT)

- **Modes.** Burning ("Tokens are burned on the source chain and minted on the destination chain") and locking (hub and spoke) [D, https://wormhole.com/docs/products/token-transfers/native-token-transfers/guides/deploy-to-solana/].
- **Solana requirements.** In burning mode the mint authority goes to NTT's token-authority PDA or to an SPL multisig; the release code accepts the multisig only with `m == 1` and the PDA among its signers [S]. "Before updating the mint authority, you must create metadata for your SPL token" [D]. Coremine's gate creates no metadata account [C, `docs/native-solana.md`]. Transfer-hook mints are supported from v2.0.0 [D].
- **EVM requirements.** The token must offer `mint(address,uint256)` to the manager and `burn(uint256)` [P]. `CoreToken` has the burn but not the mint [C].
- **Trust.** 13 of 19 guardians by default; the deployer may add transceivers and require several [P, https://wormhole.com/docs/protocol/infrastructure/guardians/]. The optional Global Accountant is arranged with Wormhole's contributors [P].
- **Who can change it.** The manager's owner can set peers, rate limits and transceivers, pause, and upgrade; the EVM ownership code has no renounce function [P, S]. The Solana program is deployed by the project, so its upgrade authority is the deploying key until revoked [I].
- **Precision.** `TRIMMED_DECIMALS = 8`; an amount is carried at the minimum of 8 and both sides' decimals, and the EVM manager reverts `TransferAmountHasDust(amount, dust)` when trimming would lose value [S, `evm/src/libraries/TrimmedAmount.sol`, `evm/src/NttManager/NttManager.sol` at `15d54ec`]. This is the only stock behaviour that already matches the ticket's rule. Whether the Solana side refuses dust in the same way was not read.
- **Rate limits.** One outbound limit per chain and inbound limits per source chain, replenished over a window (24 hours by default); over the limit a transfer is queued or reverts; limits start at 0 [D, https://wormhole.com/docs/products/token-transfers/native-token-transfers/configuration/rate-limiting/].
- **Supply invariant.** NTT's own security notes state global supply conservation and single redemption as invariants [S, `docs/INVARIANTS.md`, INV-001 and INV-002].
- **HyperEVM.** Wormhole calls its HyperEVM integration experimental, and NTT is not offered on the HyperEVM test network [P].

### 5.2 LayerZero OFT

- **Modes.** "a mint-and-burn mechanism for native OFTs and a lock-and-unlock mechanism for OFT Adapters" [D, https://docs.layerzero.network/v2/developers/solana/oft/overview]. Only one adapter (escrow) per mesh (section 4.2) [D].
- **Solana requirements.** "A 1 of N Multisig that serves as the Mint Authority for the SPL Token. The OFT Store is always required as a signer" [D]. Projects "should deploy their own instance of the OFT Program ... so that they own their OFT's Upgrade Authority"; renouncing it is documented as possible after verification [D]. Token-2022 extensions are partly supported and need an end-to-end test [D].
- **EVM requirements.** An OFT is itself the token; an existing token needs an adapter (escrow) [P]. A shared-mode `CoreToken` that is an OFT, or that grants mint to one, is a new contract [I].
- **Trust.** The verifier networks (DVNs) the deployer names, as required plus optional-of-N; each DVN's own signers can change behind its fixed contract address; any setting left at default follows LayerZero's defaults; on the Arbitrum–HyperEVM path the default verifier is a "dead" one [P].
- **Who can change it.** On EVM, an owner and a delegate, both renounceable by a documented procedure [P]. The Solana OFT's admin roles were not read in source.
- **Precision.** "shared decimals" (default 6); amounts are "cleaned" of dust before sending [D]; on EVM the dust stays with the sender [P]. It does not refuse; Coremine's client must.

### 5.3 Chainlink CCIP

- **Modes.** Burn-mint and lock-release pools on Solana [D, https://docs.chain.link/ccip/concepts/cross-chain-token/svm/token-pools].
- **Solana requirements.** The burn-mint pool needs the mint authority, either directly as the pool signer PDA or through an SPL multisig in which "The Pool Signer PDA must appear exactly M times" with M at most N/2 [D]. Self-registration: "Only the SPL token's `mint_authority` can call `owner_propose_administrator`"; a mint whose authority is a PDA of another program, as Coremine's is, must be registered manually by Chainlink through a request form [D, https://docs.chain.link/ccip/concepts/cross-chain-token/svm/registration-administration]. Pool programs are either Chainlink's deployed programs or self-deployed copies "retaining upgrade authority" [D].
- **EVM requirements.** No self-service registration for a token with no `owner()` or `getCCIPAdmin()` [P].
- **Trust.** Chainlink's oracle networks and its risk network; Chainlink's contracts change through a three-hour timelock on EVM [P]. A token administrator and a pool owner exist for good; the pool's ownership code has no renounce [P].
- **Precision.** Rounds to the destination's decimals: "Tokens burned/locked exceed tokens released"; Chainlink recommends equal decimals everywhere [D]. Equal decimals are impossible here (section 6). It does not refuse; Coremine's client must.
- **Fees.** Network fee for a token transfer: 0.35 USD from a non-Ethereum chain to Solana, 0.25 USD from a non-Ethereum chain to another non-Ethereum chain (0.315 and 0.225 USD paid in LINK), "subject to change" [D, https://docs.chain.link/ccip/billing], plus execution on the destination.
- **Rate limits.** Inbound and outbound per remote chain, set by the pool owner [D].

### 5.4 Hyperlane warp routes

- **Modes.** Collateral (escrow), synthetic (new token minted and burned) and native routes; SVM routes are supported on Solana [D, https://docs.hyperlane.xyz/docs/guides/warp-routes/evm-svm-warp-route-guide.md].
- **Solana requirements.** A synthetic SVM route "deploys a new Token-2022 token ... whose authority is set to the deployer key" [D, https://docs.hyperlane.xyz/docs/guides/warp-routes/svm/svm-warp-route-guide.md]. It does not adopt an existing mint, so for Coremine's gate mint Hyperlane can only be an escrow (collateral) on Solana [D, I]. The deployer key owns the deployed programs, and the guide advises transferring ownership to a multisig [D].
- **EVM requirements.** Collateral route around `CoreToken`, or a synthetic token that would not be the mined token [P].
- **Trust.** The validators named in the route's security module; a static multisig module fixes their keys for good; the mailbox has an owner [P]. The Solana module and mailbox owners were not read.
- **Precision.** Configured per chain (`decimals`, `remoteDecimals`); the guide bridges 18-decimal EVM tokens into 9 decimals on Solana [D]. Rounding behaviour was not established.
- **Consequence.** With Coremine's mints as they are, Hyperlane gives only architecture 4.2. Architecture 4.4 can use Hyperlane's mailbox for messages alone [I].

### 5.5 Axelar Interchain Token Service

- **Reach.** Solana mainnet integration live since 2026-06-03, bringing general messages and ITS [D, https://www.axelar.network/blog/axelar-solana-mainnet; https://docs.axelar.dev/dev/general-message-passing/solana/intro/].
- **Solana behaviour.** On arrival "the ITS program handles the Gateway validation, mints/unlocks the tokens, and then calls your program's `execute_with_interchain_token` instruction via CPI" [D, https://docs.axelar.dev/dev/send-tokens/solana/its/]. How an existing SPL mint is registered and what happens to its mint authority was not documented on the pages read.
- **Trust.** Axelar's verifiers and its hub chain; the EVM service is upgradeable and pausable by Axelar's governance; anyone may register any token as canonical [P].
- **Precision.** The hub converts by integer division when the source has more decimals, dropping the remainder, and refuses only overflow [S, `contracts/interchain-token-service/src/contract/execute/interceptors.rs`, `destination_amount`, in axelar-amplifier at `38ee41e`]. It does not refuse dust; Coremine's client must.

### 5.6 Not realistic now, or not examined

- **Light clients and zero-knowledge consensus proofs.** SP1 Helios "verifies the consensus of a source chain in the execution environment of a destination chain", with Ethereum as the documented source and EVM destinations [D, https://github.com/succinctlabs/sp1-helios]. No primary source found describes a production verifier of Solana consensus on an EVM chain, or of HyperEVM consensus on Solana. A third-party project page places a Solana consensus light client on a 2027 roadmap (Bankai, via https://solanacompass.com/projects/bankai, not a primary source). Treated as unavailable for this decision [I].
- **A project-run committee.** A fixed set of the project's own signing keys attesting burns, verified by both endpoints of section 4.4. Cheap and simple; trusts keys the project holds, which conflicts with a token that otherwise has no key [I].
- **Circle CCTP** carries USDC only. **deBridge** and other intent or liquidity networks move value by market makers rather than issuing one currency; not examined.

## 6. Unit conversion

- **The rule.** With Solana decimals `d` (at most 18), an EVM amount `a` in wei converts to `a / 10^(18-d)` only when `a mod 10^(18-d) = 0`, and is otherwise refused. A Solana amount `s` converts to `s × 10^(18-d)` exactly. With a bridge of carried precision `p` (at most `d`), the transferable amounts are the multiples of `10^(18-p)` wei and of `10^(d-p)` Solana minor units; anything else is refused before sending [I].
- **The u64 bound.** Under architectures 4.3 and 4.4 the whole global supply can end up on Solana, so `global supply × 10^d` must fit u64 (18,446,744,073,709,551,615). With the PRRP figures (section 3) the global supply is about 307.0 million coins if one schedule is split, and about 614.0 million if both families keep a full schedule. Then `d ≤ 10` holds in both cases (614,035,087.59 × 10^10 ≈ 6.14 × 10^18), and `d = 11` fails in both (about 3.07 × 10^19 and 6.14 × 10^19) [I, arithmetic].
- **Effect of each bridge.** At the PRRP example's `d = 6`: NTT carries 6 (the minimum of 8 and 6), LayerZero 6 by default, the others 6 as well because the Solana side has only 6. So every crossing amount is a multiple of 10^12 wei. A mined EVM reward such as 41,666.666666666666666666 coins cannot cross whole; under the refusal rule the holder keeps the sub-micro-coin remainder on EVM [C for the budget figure, I for the rest].
- **Where it is tested.** Ticket 13's second criterion asks for refusal tests. Under 4.4 they belong to Coremine's endpoints on both sides; under 4.3 to the client that builds bridge transfers, plus a check that the bridge never delivers less than was burned [I].

## 7. Costs

| Item | Figure | Label |
|---|---|---|
| CCIP network fee, token transfer, non-Ethereum chain to Solana | 0.35 USD (0.315 in LINK), plus destination execution | [D] |
| CCIP network fee, token transfer, between two non-Ethereum chains (Solana to an EVM chain other than Ethereum) | 0.25 USD (0.225 in LINK) | [D] |
| LayerZero, Hyperlane, Axelar transfer fees, EVM to EVM, for scale | about 0.26, 0.21 and 0.02 USD from Arbitrum to HyperEVM | [P] |
| Wormhole core message fee | 0 on the EVM chains read; delivery is paid to an executor by an off-chain quote | [P] |
| Solana rent for a deployed program's data | 5.08065024 SOL per 1,000,000 bytes; 0.00065024 SOL for an empty account (`solana rent`, mainnet-beta) | [M] |
| Time | From an EVM rollup, bridges that wait for finality wait 17 to 25 minutes; others act within seconds and trust the sequencer; from HyperEVM, seconds | [P] |

Not obtained: any fee quote for a Solana lane other than CCIP's table, per-transfer Solana account rent for each bridge's inbox or claim accounts, and the size of each bridge's Solana program. No transfer was sent.

One-off code cost by architecture [I]: 4.2 none in the tokens; 4.3 a shared-mode `CoreToken` and a shared-mode gate with a multisig authority, plus configuration of the stock bridge on both sides; 4.4 the same two shared-mode programs with message verification, replay records and the clock cap, plus independent review of all of it.

## 8. Failure and recovery

| Event | 4.2 Escrows | 4.3 Stock burn and mint | 4.4 Own endpoints |
|---|---|---|---|
| Verifier set stops attesting | Coins in flight stay locked at source; nothing else changes | Coins in flight are burned and not yet minted; if the route has no owner, they stay so | The same as 4.3 |
| Verifier set forges | Escrows can be emptied | Unbounded creation on either family, limited by rate limits (owner-set) and any EVM clock cap | Creation up to the clock cap on each family |
| Bridge owner or upgrader turns hostile | The same as a forgery | The same as a forgery, and on EVM, holders' standing approvals to an upgradeable manager [P] | Only what the messaging layer's owner can do to message authenticity; the endpoints have no owner |
| Repair | An owned route can replace verifiers; an ownerless one cannot | The same | Endpoints cannot be repaired if ownerless; a new shared deployment would be a new currency |
| Native deployments | Unaffected | Unaffected (separate mode) | Unaffected (separate mode) |

## 9. What could not be established

1. Which bridges have a live lane between Solana mainnet and a specific EVM chain (HyperEVM, Arbitrum or another), and at what verifier configuration. Only presence on each chain is known [P, D].
2. Whether NTT's Solana program refuses dust as its EVM manager does; how Hyperlane's SVM route rounds; the Solana OFT's admin roles and whether they can be renounced; how Axelar's Solana ITS registers an existing mint and what it does with the mint authority.
3. Whether any stock Solana program could mint through a gate instruction rather than the token program. None of the documentation read describes it.
4. Real fees and rent for a Solana transfer under any bridge, and real end-to-end times.
5. Clock skew between an EVM chain's `block.timestamp` and Solana's `Clock`, which the clock cap of section 4.3 needs a margin for.
6. The security of any design sketched here: the clock cap, the shared-mode token and gate, and a fork of NTT. All need independent review.

## 10. The decision the owner must make

Ticket 13 stays blocked until the owner answers the first three questions; the last three can take the defaults shown unless the owner says otherwise.

1. **Supply architecture.** (a) Own endpoints over a messaging layer (4.4): both families mine, every coin creation stays inside the gate and the token, Coremine enforces exact conversion and a clock cap, and it is the most code. (b) A stock bridge holding mint power (4.3): less code, but bridge-created coins bypass the gate and are bounded only by the bridge's owner-set rate limits. (c) Escrows on both sides (4.2): no token change, but transfers depend on escrow liquidity and it is not one currency. (d) One family mines (4.1): simplest, but fails the ticket as written.
2. **Messaging layer or bridge, and its verifier set.** Wormhole (13 of 19 guardians, plus optional transceivers; refuses dust natively), LayerZero (two or more named DVNs; ownerless EVM route documented), Hyperlane (fixed validator keys possible; only an escrow on Solana unless used for messages alone), Chainlink CCIP (Chainlink's networks; manual registration and a permanent token administrator), or Axelar (Axelar's verifiers; Solana live since June 2026). The owner names one, and whether several must agree.
3. **Schedule.** Whether the shared currency's emission is the sum of a full EVM schedule and a full Solana schedule (about 614 million PRRP-sized coins at most), or one schedule split between the families (about 307 million), and if split, in what proportion.
4. **Owner or ownerless.** Default: ownerless, as `CoreToken` and the gate are; the consequence is that a stopped verifier cannot be replaced. An owned route can be repaired and can be robbed.
5. **Solana decimals.** Default: 6, as in the PRRP Solana example. Any value up to 10 fits u64 for PRRP-sized schedules; above 8 gains nothing under Wormhole, whose carried precision is 8.
6. **Which EVM chains share the currency.** Default: one EVM chain plus Solana. Each further EVM chain is another endpoint pair and another verifier path.

When the owner has answered 1 to 3, the answers become an ADR (ticket 13's first criterion) and the conversion and its refusal tests (the second criterion) can be built against the chosen architecture.

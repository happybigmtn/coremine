# PRRP annex: the token, the mining contract and the reference miner

This annex gives the exact rules for the PRRP token, for the mining contract that creates most of it, and for the open miner program the operator publishes. PRRP is the token that is the only collateral of the PRRP exchange; it is created by mining and by one airdrop, and by nothing else. The main document is `docs/specs/prrp.md`, and terms are defined in `GLOSSARY.md`.

Notation. `‖` joins byte strings end to end, every field at a fixed length. "Hash" is Keccak-256. One PRRP is 10^18 base units. `x >> k` is `x` halved `k` times with the remainder dropped each time. A "mining epoch" is one numbered round of mining; after this sentence "epoch" alone means a mining epoch.

## 1. The PRRP token

### 1.1 Form

- PRRP is a standard fungible token with 18 decimals, name and symbol `PRRP`, no fee on transfer, no rebase and no callback. A transfer moves exactly the stated amount. It is written for this project; if it is built on a library, that library's licence notice is kept.
- It supports approval by signature, so an approval needs no transaction from the holder.
- It has no owner, no role, no pause, no blocklist, no changeable value and no successor. No function sets or changes who may create PRRP.
- Any holder can destroy its own PRRP. The exchange uses this to destroy open fees.
- No address or value that would link the token to a HyperCore spot listing is written into it.
- The token is identified by chain, address and code hash, never by its ticker.

### 1.2 Two creation paths and their counters

PRRP is created in two ways only. Each has its own lifetime counter and its own ceiling, and destroying PRRP lowers neither counter.

| Path | Who can use it | Counter | Lifetime ceiling |
|---|---|---|---|
| Mining | The mining contract only, whose address is fixed at construction | `minedTotal` | 291,666,666.666666666666536 PRRP |
| Airdrop | Anyone, for an entitled address, with a Merkle proof | `airdroppedTotal` | 15,350,877.192982456140344 PRRP |

Total supply always equals `minedTotal + airdroppedTotal` less everything destroyed. The largest possible supply is 307,017,543.859649122806880 PRRP, of which the airdrop ceiling is exactly 5% and one nineteenth of the mined ceiling.

### 1.3 The mined ceiling at a given time

The token enforces its own ceiling on mined PRRP, independent of the mining contract's logic, so that a faulty mine cannot exceed the schedule. The token stores four immutable values that it shares with the mine: `B`, the first-era epoch budget; `W`, the work-window length in seconds; `H`, the era length in epochs (3,500 on every deployment meant for use); and `t0`, the earliest time at which mining may start.

- Before `t0` the mined ceiling is zero and every mint by the mine is refused.
- At time `t ≥ t0`, let `k = floor((t − t0) / W)` be the number of whole work windows elapsed. The mined ceiling is the sum of the scheduled budgets of the first `k` slots, where slot `i` (counting from 1) has budget `B >> floor((i − 1) / H)`. Slots after the seventy-sixth era (the 266,000th slot when `H` is 3,500) add nothing. The sum is computed from whole eras plus a remainder, never by a loop over slots.
- A mint of `amount` by the mine at time `t` is accepted only if `minedTotal + amount ≤ ceiling(t)`.

The `j`-th epoch that is not void cannot start before `t0 + (j − 1) × W` and cannot be collected before its start plus two windows, and its budget is never larger than the budget of slot `j`. An honest mine therefore never reaches the bound. With the values in section 6 the bound grows by 41,666.666666666666666666 PRRP for each whole hour in the first 3,500 hours after `t0`, which is 999,999.999999999999999984 PRRP for every 86,400 seconds.

### 1.4 The airdrop claim

The airdrop gives PRRP to addresses that held PAPER, the token of the launched Papertrade exchange, at one snapshot block. The list of entitlements is fixed in the token's code as a Merkle root, so no key and no distributor is involved.

- **Entry point.** Anyone may call `claimAirdrop(account, amount, position, path)`. It creates exactly `amount` PRRP for `account`, once. It never creates PRRP for any other address, and the caller receives nothing.
- **When.** A claim is accepted from `t0` until the mine reports that the second era has begun, that is, while the era the mine reports is 1 (section 3.3). From the first seeded epoch of the second era every claim is refused, and whatever was not claimed is never created. Because void epochs lengthen an era, the closing moment has no calendar date.
- **Checks, in order.** The time is at or after `t0`; the mine's era is 1; `account` has not claimed; the leaf is under the compiled root by the position and path supplied; `airdroppedTotal + amount` does not exceed the airdrop ceiling. Then the account is marked claimed, the counter rises and the amount is created.
- **Tree.** A leaf is `hash(0x00 ‖ "PRRP-airdrop" ‖ account ‖ amount)`, with the label as ASCII bytes, the account as 20 bytes and the amount as 32 bytes, most significant byte first. An inner node is `hash(0x01 ‖ left ‖ right)`. The two prefixes keep a leaf from being presented as an inner node. The position and path are read exactly as for an aggregated commitment (section 3.5): bit `k` of the position says whether the node held at level `k` is the left (0) or the right (1) one. A path has at most 32 siblings and the position is below two to the power of the number of siblings.
- **Entitlements.** Each entitled address has one leaf. Entitlement is in proportion to PAPER held at the snapshot block, with staked PAPER counted for its staker and never for the staking contract, and with no cap per address. The entitlements sum to the airdrop ceiling exactly: each is rounded down to a base unit, and the base units left over are given one each to the entitlements with the largest fractional remainders, ties broken by ascending address. A contract that held PAPER is entitled at its own address; nothing is remapped to another address.
- **Reads.** The root, the ceiling, `airdroppedTotal`, and whether a given account has claimed.
- **Test network.** The test-network token carries the root of a small published rehearsal list, labelled artificial.

How the snapshot is taken and how the list is published and checked before it is compiled in are in `deployment-and-gates.md`.

### 1.5 How the token and the mine learn each other's address

The token's creator is a constructor value that cannot change. The first choice is that the mining contract's constructor creates the token. Whether that fits HyperEVM's limit of 49,152 bytes on creation code is measured in the first ticket that builds the two contracts.

If it does not fit, a deployment factory is used: a small contract with one function that can be used once. One call creates the token, naming as creator the address the mining contract is about to have, and then creates the mining contract. The factory computes both addresses from its own address and its count of contracts created. It accepts only creation programs whose hashes equal values compiled into it, supplied to the call as two separate programs. It then checks that each contract names the other and that both carry the same `B`, `W`, `H` and `t0`. If either creation or any check fails, the whole call fails and nothing is left on chain. The factory has no other function and no right to create PRRP. Nothing is announced until a read shows each contract naming the other.

## 2. Group, fixed values and encodings

**Group and modulus.** All arithmetic is on whole numbers modulo `N`. On every public network `N` is the 2,048-bit RSA-2048 challenge number. A value `x` and `N − x` count as the same element, and the smaller of the two is its canonical form. `N` is identified in hashes by the hash of its 256-byte encoding, called the modulus identifier. The contract uses HyperEVM's built-in modular-exponentiation operation.

Mining rests on the setup assumption: the belief, which cannot be checked, that nobody knows the two secret prime factors of `N`. Anyone who knew them could produce valid mining claims without doing the work, and nothing on chain could tell. A mainnet proposal states this reliance in words for the owner's authorization, with a ceremony of the project's own to produce a different number as the stated alternative.

**Fixed values.** All are constructor arguments, stored so that nothing can change them, and no later call supplies any of them.

| Symbol | Meaning |
|---|---|
| `N` | The modulus |
| `T` | The number of squarings in one delay computation |
| `W` | The work-window length, in seconds |
| `P` | The proof-window length, equal to `W` |
| `B` | The epoch budget of the first era, in base units |
| `R` | The number of rounds of the primality test |
| `H` | The era length, in seeded epochs: 3,500 on every deployment meant for use |
| `t0` | The earliest time at which epoch 1 may start |

The hint width (16 bits) and the longest path (24 siblings) are compiled constants. Constructor arguments are used for the eight values, and not compiled constants, so that local tests with short epochs, a short era and a test modulus, and the throwaway rehearsal with its era of 72 epochs, run the same code that is deployed. On a public chain the constructor refuses any set of values other than the one approved for that release (`deployment-and-gates.md`). Checking only some of them is not enough: with `T = 1` a mining claim needs one squaring, and with `R = 0` no primality is tested.

**Encodings.** In every hash input a label is its ASCII bytes with no terminator; a whole number (chain number, epoch number, `T`, a round counter, a candidate prime) is 32 bytes, most significant byte first; the hint `j` is 2 bytes; an address is 20 bytes; a hash is 32 bytes; and a value modulo `N` is exactly 256 bytes, most significant byte first. A one-byte field is written `0x00` or `0x01`.

**The six labels.** The labels are the byte strings `PERP-seed`, `PERP-base`, `PERP-commit`, `PERP-digest`, `PERP-prime` and `PERP-mr`, exactly as written. They are protocol bytes, not a token name, and must not be changed to match the token's name: published test vectors and miners depend on them.

**Test vectors** are published with the contracts for the seed, the base and its nine blocks, the commitment, the tree and its paths, the digest, the candidate prime and the test values of the primality test. The vectors for the tree include one in which ordering each pair by position and ordering it by size give different roots.

## 3. The mining contract

The mining contract has no owner, no role, no pause, no adjustable value and no rule for appointing a successor. It does not know any exchange's address. It does not limit the number of verified claims, select among miners, check who did a computation, or give an address any standing for having mined before. Reward follows processor cores: there is no identity check and no limit per person.

### 3.1 What an epoch stores

Epochs are numbered 1, 2, 3 and so on in the order they start. For epoch `n` the contract stores: the number of its starting block; `start`, `commitDeadline` and `proofDeadline`; copies of `prevSeed` and `prevDigest`; its seed, once fixed; its commitment digest; its stored budget; and its count of verified claims. The contract also keeps `seededCount`, the number of epochs whose seed has been fixed.

`now` is the timestamp of the executing block, in seconds. Deadlines are block timestamps and nothing ever extends them.

### 3.2 The epoch state machine

An epoch is in exactly one state, tested in this order.

| State | Condition |
|---|---|
| Void | It has no seed, and either the starting block's hash can no longer be read (more than 256 blocks have passed) or `now ≥ commitDeadline` |
| Seed pending | It has no seed |
| Work window | `start ≤ now < commitDeadline` |
| Proof window | `commitDeadline ≤ now < proofDeadline` |
| Final | `now ≥ proofDeadline` |

Before epoch 1 starts the mine as a whole is *not started*. A read returns the latest epoch started with its state, and whether the next epoch can be started now.

**Starting.** Anyone may start epoch `n + 1` once `now ≥ commitDeadline(n)`, or at once if epoch `n` is void. Epoch 1 may start at any time from `t0`. In one step the contract stores the number of the starting block; `start = now`; `commitDeadline = now + W`; `proofDeadline = now + W + P`; the epoch's initial digest (section 3.5); `prevSeed` and `prevDigest`, the seed and the frozen digest of the most recent earlier epoch that has a seed; and the epoch's budget (section 3.3). Copying the previous seed and digest at the start means nothing done afterwards can change what the new seed depends on. Time during which no epoch is running creates nothing and no later entitlement.

**Fixing the seed.** The seed is fixed in a second step, from the hash of the starting block itself, which no transaction inside that block can read. Anyone may call a function that stores

`seed(n) = hash("PERP-seed" ‖ chain number ‖ mining contract address ‖ n ‖ prevSeed ‖ prevDigest ‖ hash of the starting block of epoch n)`.

The seed is stored only when all four hold: the epoch has no seed yet; the executing block is later than the starting block; it is among the 256 blocks for which HyperEVM still returns the starting block's hash; and `now < commitDeadline`. A zero block hash is refused. Before any epoch has a seed, `prevSeed` is zero and `prevDigest` is the initial digest formula with epoch number 0.

Storing the seed is the only step that adds one to `seededCount`, and it happens at most once for an epoch: the epoch leaves the state "seed pending" and never returns to it. A call to fix the seed of an epoch that already has one succeeds and changes nothing: it stores nothing, leaves `seededCount` as it is and emits no event. The commitment entry points of section 3.5 fix the seed only when the epoch has none. Were a repeated call allowed to count again, anyone could advance the era at will by fixing one epoch's seed many times, which would close the airdrop, make FUN transferable and use up the emission schedule early.

A miner does not wait for that transaction: it reads the starting block's hash from the chain and computes the seed itself. The first commitment recorded for an epoch fixes the seed in the same transaction if nobody has done so, but an honest miner's first commitment arrives after tens of minutes of computation, and the hash can be read for only about four minutes. In practice someone must send the transaction early; the operator's sponsor does (`relayer-and-services.md`), and anyone else may.

**Void epochs.** A void epoch accepts no seed, no commitment and no proof, creates nothing, does not count toward an era, and lets epoch `n + 1` start at once. The first limit is counted in blocks and the second in seconds, so a halt of the chain longer than the work window during which fewer than 256 blocks pass still voids the epoch.

**Finality** needs no transaction: after the proof deadline the count simply can no longer change.

**Indexing.** Epoch `n + 1` cannot start before the commitment deadline of epoch `n`. When it is started at that deadline, its work window is exactly the proof window of epoch `n`, and during it a miner can prove its claim for epoch `n` and collect its reward for epoch `n − 1`. When it is started later, the two windows overlap only in part, and the proof window of epoch `n` still ends at its own fixed deadline.

### 3.3 Eras and stored budgets

An era is `H` epochs whose seed was fixed, which is 3,500 on every deployment meant for use; the figures below use 3,500. Void epochs do not count, so an era has no fixed length in time; with none void it lasts 3,500 hours, about 145.8 days.

- When epoch `n` starts, the contract computes `s = seededCount + 1`, the place this epoch will take among seeded epochs if its seed is fixed, and `e = floor((s − 1) / H) + 1`, its era. It stores `budget(n) = B >> (e − 1)`. The previous epoch's seed can no longer be fixed when the next one starts, so `seededCount` is settled at that moment.
- `budget(n)` is zero for every epoch assigned to the seventy-seventh era or a later one. The seventy-sixth era, whose budget is one base unit, is the last whose epochs have a budget. After it the mine reports `emission_ended`; it keeps running and has no other final state. Rewards verified in earlier epochs stay collectable for ever from their stored budgets (section 3.7), so PRRP can still be created by a late collection after the seventy-sixth era has ended; the mine has no rule that refuses a mint because of the current era.
- The mine exposes one read of the current era: 1 before any seed has been fixed, and afterwards the era of the most recently seeded epoch. The FUN token, the PRRP token's airdrop path and the exchange all read this value.

| Era | Budget per epoch (PRRP) | Share of all mined PRRP created by its end |
|---|---|---|
| 1 | 41,666.666666666666666666 | 50% |
| 2 | 20,833.333333333333333333 | 75% |
| 3 | 10,416.666666666666666666 | 87.5% |
| 4 | 5,208.333333333333333333 | 93.75% |
| 5 | 2,604.166666666666666666 | 96.875% |

The first era creates at most 145,833,333.333333333333331 PRRP.

### 3.4 The base of a delay computation

For epoch `n` and recipient address `r` the contract itself computes the starting value `g`; no part of it comes from the caller.

1. `h = hash("PERP-base" ‖ chain number ‖ mining contract address ‖ modulus identifier ‖ n ‖ seed(n) ‖ T ‖ r)`.
2. Expand `h` to 2,304 bits. Block `i`, for `i` from 0 to 8, is `hash(h ‖ i)` with `i` as 32 bytes. The nine blocks are joined with block 0 first and block 8 last, and the 288 bytes are read as one number, most significant byte first.
3. Reduce it modulo `N`, square it modulo `N`, and take the canonical form.
4. Refuse the values 0 and 1.

The delay computation is `y = g` squared `T` times modulo `N`, in canonical form. The width of step 2 matters: a base as short as one hash would let one evaluation serve many addresses.

### 3.5 Commitments

`c = hash("PERP-commit" ‖ chain number ‖ mining contract address ‖ n ‖ r ‖ y)`, with `y` as exactly 256 bytes in canonical form.

A commitment or a root is recorded only for an epoch whose seed is fixed and whose work window is open. A call that arrives while the epoch has no seed and the seed can still be fixed fixes it first; a call for an epoch that already has its seed leaves the seed and the count of seeded epochs untouched. A call in the starting block itself is refused with `seed_not_available`, and a call for a void epoch with `epoch_void`. Under those conditions anyone may do either of the following, for any recipient.

- **Direct commitment:** record `c` for epoch `n`.
- **Aggregated commitment:** record a root for epoch `n`. A root is the top of a binary hash tree whose leaves are `hash(0x00 ‖ c)` and whose inner nodes are `hash(0x01 ‖ left ‖ right)`. A proof under a root carries the leaf's *position*, a whole number, and the *path*: the list of sibling hashes from the leaf upward. At level `k`, counting from zero at the leaf, the node the contract holds is the left one when bit `k` of the position is zero and the right one otherwise. A path has from 0 to 24 siblings, and the position must be below two to the power of the number of siblings, so a root that is itself a single leaf has an empty path and position zero. The contract takes no count of leaves and fixes only how a path is read, not how a tree is built: a tree whose builder ordered each pair by size is accepted when the position supplied describes that order.

**Digest.** The digest of epoch `n` starts as `hash("PERP-digest" ‖ chain number ‖ mining contract address ‖ n)`. Every direct commitment and every root updates it: `digest = hash(digest ‖ kind ‖ value)`, where `kind` is one byte, `0x00` for a direct commitment and `0x01` for a root, and `value` is the 32-byte commitment or root. A record is identified by its epoch, its kind and its value together. Recording again a value already recorded under the same kind for the same epoch succeeds, changes nothing and leaves the digest as it was. A value recorded under one kind never counts as recorded under the other; otherwise an outsider could copy a pending root into a direct commitment and leave every miner under that root unable to prove. Nothing is accepted after the commitment deadline, so the digest is frozen there.

Any number of commitments may exist for one recipient, true or false. None occupies a slot, and only one that is later proven counts.

### 3.6 The proof and the primality check

During the proof window of epoch `n`, anyone may submit for recipient `r`: the result `y`, the proof value `π`, a 16-bit hint `j`, and, for an aggregated commitment, the root, the leaf's position and the path. The contract performs these checks in order and refuses on the first failure.

1. Epoch `n` is in its proof window, and `r` has no verified claim for epoch `n` yet.
2. `y` and `π` are each exactly 256 bytes. `1 < y ≤ (N − 1) / 2`. `1 ≤ π ≤ (N − 1) / 2`. A miner whose honest proof value is above the half replaces it by `N − π`. A proof value of one is allowed, because it is the honest value of a short computation; a proof value of zero is refused.
3. The commitment `c` computed from `n`, `r` and `y` is recorded directly for epoch `n`, or its leaf is under a recorded root of epoch `n` by the position and path supplied.
4. Compute `g` as in section 3.4.
5. Compute the candidate prime `ℓ = hash("PERP-prime" ‖ chain number ‖ mining contract address ‖ modulus identifier ‖ n ‖ seed(n) ‖ T ‖ r ‖ g ‖ y ‖ j)`, then set its top bit and its two lowest bits to one.
6. Test `ℓ` for primality with `R` rounds of the Miller-Rabin test, numbered from 0 to `R − 1`. For round `i` the contract joins two hashes, `hash("PERP-mr" ‖ ℓ ‖ i ‖ 0x00)` and `hash("PERP-mr" ‖ ℓ ‖ i ‖ 0x01)`, with `ℓ` and `i` as 32 bytes each; reads the 64 bytes as one 512-bit number `U`, most significant byte first, never cut to 256 bits; and uses the test value `2 + (U mod (ℓ − 3))`, which lies in the range 2 to `ℓ − 2`. Because the two lowest bits of `ℓ` are one, `ℓ − 1` is twice an odd number `d`, and each round is a single check: the test value raised to `d` modulo `ℓ` must be 1 or `ℓ − 1`. No loop in the contract has a length that depends on the caller.
7. Compute `q = 2^T mod ℓ` with the built-in operation.
8. Compute `a = π^ℓ mod N` and `b = g^q mod N` with the built-in operation. Each call must succeed and return exactly 256 bytes.
9. Compute `z = a × b mod N`. Accept only if `z = y` or `z = N − y`.
10. Mark `r` as verified for epoch `n`, add one to the epoch's count and emit an event carrying `n`, `r` and `y`.

This is Wesolowski's proof with a miner-supplied hint. The hint lets the contract test one candidate instead of searching for a prime. Hashing the whole statement, including `T`, into the prime closes the known attack in which a proof for a short computation is presented for a long one. Two hashes are used for each test value because `ℓ` lies between 2^255 and 2^256, and reducing a single 256-bit hash modulo such a number would make some test values twice as likely as others.

**What can be said about the primality check.** If the hash behaves as a random function, the chance that any composite is accepted in `Q` attempts is at most `min(1, Q × (1/4 + δ)^R)`, where `δ` is below `2^(−258)` and `Q` counts every candidate an attacker can try: every hint, every recipient and every other input it can vary. With `R = 64` one attempt succeeds with probability about `2^(−128)`, and an attacker able to make `2^64` attempts has used up about 64 of those 128 bits. No cryptographer has reviewed this arithmetic. `R = 64` is a provisional value; the outside cryptographic review decides the final number together with the total chance of a false acceptance that is acceptable once repeated attempts are counted.

### 3.7 Collection and reward arithmetic

Once epoch `n` is final, anyone may collect for a recipient `r` that has a verified claim and has not collected. The contract marks it collected and has the token create `floor(budget(n) / count(n))` base units for `r`.

- The amount always goes to the recipient; the sender receives nothing.
- When the division gives zero, the claim is marked collected and the token is not called.
- The remainder of the division is never created. An epoch with no verified claim, and a void epoch, create nothing, then or later.
- An uncollected reward never expires.
- When more miners finish than the chain can check in time, late proofs go unpaid. There is no lottery and no selection.

Worked examples, first era: 1,000 verified claims pay 41.666666666666666666 PRRP each and leave 666 base units uncreated; ten verified claims pay 4,166.666666666666666666 PRRP each; one verified claim takes the whole 41,666.666666666666666666 PRRP.

### 3.8 Entry points that carry several items

One entry point takes several proofs in one transaction; one collects for several epochs or recipients; and one combines a proof for one epoch with a collection that names its own epoch and recipient. The collection is not tied to the epoch before the proof's, because after a void epoch or a missed collection the reward a miner wants is an older one.

In each of them every item succeeds or is skipped by itself and is reported in an event. An entry whose recipient is already verified, or whose proof fails, is skipped. A collection that cannot be paid (already collected, no verified claim, or an epoch not yet final) is skipped and never undoes a proof sent with it. A proof that fails never undoes a collection. Each item is given a compiled minimum of gas before it starts and runs so that its failure, running out of gas included, cannot undo another item; if the creation of PRRP for an item fails, that item's collected mark is undone with it. The number of items in one call has a compiled limit, set by measurement.

Combining many proofs into one shared proof value is not designed. It is built and measured only if the simple batch does not reach the target.

### 3.9 Planning figures for cost and capacity

These are planning figures, not measurements of the built contracts; the measurements are a gate (`deployment-and-gates.md`, section 6). A one-hour proof window contains about 60 large blocks of 30 million gas, 1.8 billion gas in all. At an assumed 380,000 gas for a proof sent by itself with 64 primality rounds, 1,000 proofs use 380 million gas, about 21% of all large-block gas in the hour, and at most 4,680 proofs fit even with nothing else in the blocks.

The first test-network deployment is therefore qualified against 1,000 verified claims an epoch. A figure of 5,000 is only a scaling experiment, and no constant depends on it.

## 4. The reference miner program

The operator publishes an open miner program so that nobody needs to write fast arithmetic code to take part.

- **Platforms.** Prebuilt for Linux on 64-bit Intel, AMD and ARM processors and for macOS on Apple processors. Windows is served by a container image. It uses one processor core for one recipient. It uses the faster arithmetic path available on processors without the newest vector instructions, so that the public program, and not a private one, is what qualifies a core.
- **What it does, in order.** Reads the current epoch from the chain, starting the next one if none is running and fixing its seed if nobody has. Computes the base for its recipient and runs the delay computation, saving intermediate values to disk at a regular spacing. Computes the commitment and delivers it, through one or more aggregators or directly. Confirms the commitment is on chain: for an aggregated commitment it obtains its path and checks it against a root it reads from its own chain source. If it holds no checked path by the fallback cutoff (by default five minutes before the commitment deadline), it records a direct commitment. After the commitment deadline it builds the proof from the saved values while already computing the next epoch. It submits the proof, and with it collects the oldest final epoch in which its recipient has a verified claim not yet collected; if more than one such epoch is outstanding it collects the rest through the entry point for several collections, a bounded number per call. Once a collection has reached the confirmation depth, it can produce the two signatures, for exactly the amount collected, that move the reward into the exchange.
- **Keys.** Computing, committing and proving need no key of the recipient: the work is tied to an address, not to a signature. Only the optional deposit signatures need the recipient's key, and the program runs with that step disabled by default. Those two signatures name the amount collected, which is not known until the epoch is final, so a sponsored deposit needs the recipient's key shortly after each collection. A deposit made this way adds to the account's available balance in the exchange, which a live session key of that account can put at risk (`interfaces.md`, section 6.1); the program says so when the step is enabled.
- **Saved values.** The proof is built from intermediate values saved during the computation. The program must save them: without them, proving takes longer than computing, and a miner could not prove one epoch while computing the next. With a value saved every 8 squarings, proving is planned at about 13% of the time of computing. The program resumes from the last saved value after a restart. The spacing the published program uses is chosen by measurement, and the documentation states the memory and disk it needs: one 256-byte value every 8 squarings over 1.9 billion squarings would be about 60.8 billion bytes, and wider spacings need far less.
- **Seed checks.** The program computes the seed from the starting block's hash as soon as it can read that block. It checks the starting block and the seed against the chain again throughout the epoch, including just before it delivers a commitment and just before it submits a proof. If either has changed, it discards the saved values that belong to the old seed and starts again only if enough of the work window remains. It does not wait for the confirmation depth before computing.
- **Paths in incident mode.** The program treats a path as checked when its root has reached the confirmation depth, or, while the services report incident mode, when the root is first included on the branch its chain source shows; in the second case its output says so.
- **What it says about sponsorship.** When an epoch starts, the program reads the sponsor's offer for that epoch and reports, before it computes, one of two things: that a budget is available for this epoch and no individual service is reserved, or that the epoch has no offer. It never reports that its own proof is funded.
- **Output.** One JSON object per step, with stable field names and the same refusal codes as the rest of the interface (`interfaces.md`).

**The benchmark.** A command measures the machine's sustained speed on the complete workload on one core (computing, saving values and proving together) for one minute and reports whether the machine clears the speed floor and by what margin. The verdict is provisional: the first full epoch is monitored, and the program reports if the measured margin falls below a stated percentage.

**The published formula.** If the reference machine needs a fraction `u` of the work window, a pipeline `k` times faster completes `floor(k / u)` delay computations per window, one per recipient address. The documentation states this formula and the measured range across the supported processors, and makes no claim that the advantage of fast hardware is bounded.

**Calibrating `T`.** The reference machine is one core of a 2015 desktop processor running a standard open arithmetic library. `T` is set by measuring the published miner on the reference machine doing the complete sustained job on one core: computing one epoch while proving the previous one. With `t` the measured time per squaring and `h` the proving cost as a fraction of computing, `T = u × W / (t × (1 + h))`, and `u × (1 + h)` must not exceed 1. With `u = 0.8`, a one-hour window, `h` between 9% and 13% and an estimated 1,386 billionths of a second per squaring, `T` lies between about 1.84 and 1.91 billion. That is a planning range. `T` is fixed, and recorded with its measurement, before any test-network deployment, and is then fixed for the life of the mine. A slower or interrupted core earns nothing for that epoch.

## 5. From nothing to PRRP in a wallet

| Step | When | Sent by |
|---|---|---|
| Compute the delay computation and deliver the commitment | During the work window of epoch `n` | The miner, through an aggregator or directly |
| Submit the proof | During the proof window of epoch `n`, which is also the work window of epoch `n + 1` when that epoch is started at the deadline | The miner, the sponsor, or anyone |
| Collect the reward | From the proof deadline of epoch `n` | The miner, the sponsor, or anyone; the PRRP goes to the recipient |

A miner that starts at the beginning of an epoch holds PRRP no earlier than two hours later, and one that arrives at an arbitrary moment up to about three hours later.

## 6. Constants

| Constant | Value |
|---|---|
| First-era epoch budget `B` | `floor(1,000,000 × 10^18 / 24)` base units = 41,666.666666666666666666 PRRP |
| Work window `W` and proof window `P` | 3,600 seconds each |
| Era length `H` | 3,500 seeded epochs (72 in the throwaway rehearsal only) |
| Last era that creates anything | The seventy-sixth |
| Largest mined supply | 291,666,666.666666666666536 PRRP |
| Airdrop ceiling | 15,350,877.192982456140344 PRRP |
| Largest possible supply | 307,017,543.859649122806880 PRRP |
| Squarings `T` | Not set; planning range 1.84 to 1.91 billion; fixed by the calibration above |
| Primality rounds `R` | 64, provisional |
| Hint width | 16 bits |
| Longest path for an aggregated commitment | 24 siblings |
| Longest path for an airdrop claim | 32 siblings |
| Blocks within which a seed must be fixed | 256, and before the commitment deadline |
| Earliest start of mining `t0` | Set for each deployment and announced at least seven days ahead |
| Qualification target | 1,000 verified claims an epoch |
| Reference miner's default fallback cutoff | Five minutes before the commitment deadline |
| Items in one mining batch; minimum gas per item | Not set; measured on the built contracts |

## 7. What cannot be repaired

The token and the mine cannot be changed after deployment. A compromise of the modulus, a flaw in the checking code, a rise in the chain's price for the built-in operation, or faster hardware cannot be answered by changing them. The airdrop list, the halving schedule and the moment airdrop claims close are fixed for the life of the token.

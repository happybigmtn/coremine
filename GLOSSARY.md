# Coremine mining

Coremine distinguishes entitlement to a mining reward, permission to compute paid work, and payment of transaction costs.

## Language

**Coremine**:
The open-source engine: this repository, its programs and clients, and its documentation site.
_Avoid_: using it as the name of a coin

**CORE**:
The casino games' coin, a currency launched with Coremine. Balances, amounts, mining rewards, deposits and the team allocation are counted in CORE. On devnet it is r3 (on-chain symbol `CMR3`). Final allocation: 15% team and 35% investors, both vesting in proportion to public emission (none minted at creation), and 50% public mining; devnet r3 uses a 50/50 test profile, not the final allocation.
_Avoid_: COREMINE, CHIPS, "the Coremine coin"

**Reward recipient**:
The participant entitled to an epoch's mining reward before an authorized tip is deducted.
_Avoid_: Fee payer, sponsor

**Logical submitter**:
The participant treated as submitting the proof when an open payee determines who receives its tip.
_Avoid_: Sponsoring payer

**Sponsor**:
The participant funding another participant's transaction fees or account rent. Sponsorship grants no permission to change the reward recipient or tip route.
_Avoid_: Recipient authority

**Open payee**:
A tip route that pays the authorized logical submitter rather than an explicitly named payee.
_Avoid_: Zero-address payee, unspecified recipient

**Pre-work authorization**:
The reward recipient's permission to compute paid work for one exact deployment, epoch, tip and payee.
_Avoid_: Proof verification, permission to mint

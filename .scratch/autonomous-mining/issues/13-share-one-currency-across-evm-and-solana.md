# 13: Share one currency across EVM and Solana

**What to build:** A coin minted on either chain family is the same currency, transferable between them with explicit unit conversion that refuses rather than truncates.

**Blocked by:** None (can start immediately)

**Status:** in-progress (agent-side work prepared 2026-10-19; waiting for: Owner bridge choice: (1) supply design (own endpoints over a messaging layer / standard bridge with mint power / escrows on both sides / one family mines), (2) bridge and verifier set, (3) whether the emission schedule is two full schedules combined (~614M coins at PRRP size) or one schedule split (~307M). Answers become the ADR for ticket 13's first criterion.)

**External input:** Owner choice of bridge mechanism and trust model, from primary sources.

**Size:** L

- [ ] The bridge mechanism and trust model are decided and recorded as an ADR
- [ ] 18-decimal EVM to u64 Solana conversion refuses inexact amounts, with tests

**Resolution (2026-10-19):** Research-only progress landed: `.scratch/autonomous-mining/research/bridge-options.md` compares bridge designs and trust models from primary sources, states the exact-conversion and refusal rule with the u64 bound, and lists the owner decisions that unblock the ticket. Merged as 2bad926 (merge of ticket/am-13); documentation only, so no code tests applied. Neither acceptance criterion is met yet; the ticket waits for the owner's bridge choice.

**Follow-ups:**
- After the owner decides: write the ADR (docs/adr/0003-...), then implement the shared-mode CoreToken variant and the Solana gate change for the chosen design, plus 18-decimal to u64 conversion with refusal tests (ticket 13, criterion 2).
- Open questions recorded in section 9 of the document: whether NTT's Solana program refuses dust like its EVM manager; how Hyperlane's Solana route rounds; whether the Solana OFT's admin roles can be renounced; how Axelar's Solana ITS registers an existing mint; which bridges run a live Solana lane to the chosen EVM chain.
- Re-check the facts carried over from the PRRP 2026-10-12 study ([P]: HyperEVM presence, Wormhole's 13-of-19 guardians, EVM ownership and renounce details) for whichever bridge the owner picks, before the ADR is written.
- If a clock-based cap on bridge-created coins is adopted, measure the clock skew between EVM block.timestamp and Solana Clock to size its margin.
- Wormhole NTT burning mode requires SPL token metadata before the mint authority can be handed over; the Coremine gate creates none. Relevant only if NTT is chosen with that design.
- Independent security review of any shared-mode token or gate design.

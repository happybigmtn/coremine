# 13: Share one currency across EVM and Solana

**What to build:** A coin minted on either chain family is the same currency, transferable between them with explicit unit conversion that refuses rather than truncates.

**Blocked by:** None (can start immediately)

**Status:** needs-info

**External input:** Owner choice of bridge mechanism and trust model, from primary sources.

**Size:** L

- [ ] The bridge mechanism and trust model are decided and recorded as an ADR
- [ ] 18-decimal EVM to u64 Solana conversion refuses inexact amounts, with tests

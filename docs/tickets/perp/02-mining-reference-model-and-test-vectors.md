# 02: Reference model and published test vectors for every mining construction

**What to build:** A reviewer or a second builder gets a written, byte-level description of each construction the mining contract computes, and a file of test vectors produced by a small reference model: the seed, the base and its nine blocks, the commitment, the tree with its leaf and inner-node prefixes and its position rule, the commitment digest, the candidate prime with its forced bits, the two-hash test values of the primality test, and complete valid proofs for short delay computations on the test modulus. The research prototype in the core-time mining research directory is research scaffolding and is read for reference, not extended.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Test seam:** A Python reference model run from the command line, checked against the research prototype's own model where the construction is unchanged.

## Acceptance criteria

- [ ] Running the model regenerates the vector file byte for byte.
- [ ] The vectors include: a tree in which ordering each pair by position and ordering it by size give different roots; a single-leaf root with an empty path; a primality test value whose 512-bit number exceeds 2^256; an honest proof value of one for a very short computation; a proof value above half the modulus replaced by its canonical form.
- [ ] The model refuses the inputs the prototype study records as its first breaks: a result and proof of zero, and a proof for a shorter computation presented for a longer one.
- [ ] The written description states every field width and byte order used in a hash, and says that the primality bound is arithmetic no cryptographer has reviewed.

**Spec sections:** `docs/specs/perp-exchange.md` (version 2): Implementation Decisions 2 (Hash and encodings; the base of a delay computation; Commitment and the tree; Proof steps 1 to 10; the primality check's security budget); user stories 121 and 125; Testing Decisions (what makes a good test here).

**Out of scope:** Any contract. Any claim about the real modulus. Combining many proofs into one shared proof value.

**Stops at:** The model uses the test modulus with known factors only as a shortcut for producing vectors; nothing it produces is described as validating the setup assumption. Local chains and read-only calls only, unless this ticket says otherwise above. No transaction is sent on the HyperEVM test network (chain 998) and no real private key is loaded without the owner's own instruction; nothing here touches HyperEVM mainnet (chain 999). Existing contracts, tests, profiles and recorded results stay unchanged. Completing this ticket records implemented behaviour; it is not readiness to deploy and authorizes no signing or use of capital.

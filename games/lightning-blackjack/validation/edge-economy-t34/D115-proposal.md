# D115 proposal: Lightning Blackjack carry pre-admission and independent rounds

Ticket 34 implements the existing v2 reshuffle model, not an offer-for-value change.
The game remains not offered for value and earns no EDGE until ticket 35 qualifies the
simulator and IS chain.

1. The payable is ceil(h(m)·L), read from the v2 JSON's exact rational values. It stays
   excluded from X while open or pending redemption. Acceptance cannot release a payable
   that a pre-chance void can restore. Drawn atomically consumes/settles it; void restores
   it within its original life without double counting, or releases it if expired. A round
   accepted before expiry stays pending with its payable beyond the seventh close until
   settlement or void; missing chance cannot expire it. The journal independently rejects unsupported multipliers
   and any payable or contract exposure that disagrees with the model.
2. The event retains the required current contract exposure 2·m·L. A3/A4 additionally reserve
   max(current exposure, 50·L), the reachable chain envelope at maximum multiplier 25. A
   pending Main reserves50·max(Main,oldL), so accepting a smaller Main cannot free capacity
   that a later void would need to restore. Settlement replaces this with the new carry's
   envelope; Main≤oldL cannot grow it. This is additional pre-admission safety, not a change
   to the contract's recorded 2·m·L or payable.
3. Every non-pre-admitted fee round certifies its actual potential-adjusted law and every
   reachable state at its prospective eligible limit. The conservative A5/A6 input uses
   the smallest mean, largest variance and largest cumulant over all 12 multipliers,
   including the unboosted state. The law contains maximum split/double/insurance cash
   outcomes and next potential. A smaller Main scales down the future law and releases
   at least as much current potential, preserving the certificate. Guaranteed Main≤L
   redemption therefore skips A1–A6 even after K shrinks, without selling unreserved or
   uncertified successor exposure. At genesis 1 CHIP passes;10 CHIP's first state passes
   by itself but its reachable 25× state fails, so the fresh fee is refused upfront. The §4 35.86 CHIP limit remains an authored
   constant-Main steady-state model reference, explicitly labeled as such; it is not
   the executable fresh-fee limit. Live published limits include full chain admission.
4. Potential-adjusted gains retain 10^-18 cent precision. Probabilities floor at 10^-18;
   remainder goes to the worst outcome; next potential rounds up and released potential
   down; weighted mean rounds down, variance and log-sum-exp round up. The fixed-gain
   edge-math cumulant avoids a fictitious whole-cent loss that would refuse a safe 1 CHIP
   chain. Cash settlement remains integer cents.
   Variance does not rely on pointwise adverse rounding being monotone. Each exact gain
   lies between its adverse value and that value plus Main+L+1 raw subcent quanta. The
   second-moment upper bound sums each floored row probability times its larger squared
   endpoint and assigns the remaining probability to the largest squared endpoint across
   all rows. Subtracting the square of the lower positive mean preserves an upper bound.
   Independent exact Fraction checks cover all12 multipliers, smaller/equal/larger eligible
   fractions; synthetic public A5 boundaries independently kill omitted interval width and
   omitted probability-residual terms.
5. Fresh eight-deck rounds are independent. Reusing a draw key would otherwise create a
   correlated multi-account paid-redemption path not covered by its original certificate.
   Owner and journal enforce a unique lifetime identity for each Lightning round, including
   after settlement or void, and prohibit sharing with other games in either order.
   Duplicate-key commands fail before fee/carry consumption as invalid input; this is
   separate from economic admission. The open carry remains usable on an immediate retry
   with a fresh key. Valid paid redemption is never reconsidered under A1–A6.
   The one-account carry lifecycle also requires at most one in-flight Lightning round
   per account. Owner, admission and journal replay reject overlap as invalid input before
   fee/carry consumption; different accounts and other games remain concurrent. Settle or
   void permits retry. Defensive void projection also refuses to overwrite a different
   newer carry under corrupted ordering, preserving both recorded liabilities atomically.
6. Carry life begins in the epoch in which the settled fee round earns/books the carry.
   Its 7th daily close forfeits it once. A pre-chance void restores only an unexpired carry
   and never renews its original deadline. Wallet reattachment restores the ledger's carry;
   quote/policy disclose 7 epochs and the table shows remaining life.

7. The rolling Rust buffer uses the same shared actual frozen carry/stake law as
   admission: v_h and all 81 K_h grid points use potential-adjusted gain, including the
   released current carry and charged next potential. This replaces the inherited
   generic mean-zero cash-range bound, which understated a 25× carry's variance. The
   historical drawn round uses its actual state, not the worst successor-chain envelope
   reserved at admission. Its potential support and directed mean are also recorded
   coherently for defensive aggregation. Public hourly and closed-hour projections are
   compared with independent JSON-law arithmetic for both 2× and 25× carries.


Evidence: `INDEX.md`, independent `arithmetic.py`/`arithmetic.json`, RED/GREEN logs and
restored mutation logs in this campaign. These choices close the newly found successor
chain and duplicate-key bypasses while leaving ticket 35's separate qualification intact.

**DATA: CLEAR for the two owned-bank observation controls and their host compilation.** Source reviews are reused unchanged; no new Source vote.

Evidence `98eabca216695fd1251825fe58b36cd1750eb171` tests exact reviewed `fa309611d364242c5669595b5f3784c3248e3413`. The retained offline/locked Cargo command, jobs2 and one test thread, exited0 in6.255seconds; integrity0. Harness: two passed, zero failed/ignored, twenty filtered out,0.24seconds. Host build reports5.98seconds. Existing warnings remain verbatim.

The first test compares `getFeeForMessage` against actual LiteSVM receipt fees for a serialized legacy message containing a real Ed25519 precompile signature, nonintegral compute-price/limit fee, and System transfer. Payer debit equals transfer plus receipt fee. A separate two-transaction-signer message also has quote/receipt equality. Actual payer/absent-account balances and rent lengths0/165/4096 match bank observations. These are independent call paths through the actual bank, not an independent reimplementation of Solana fee arithmetic.

The second test confirms malformed base64/message/address and negative rent length refuse, an unavailable minimum context returns-32016, and an unknown blockhash returns null. It does not establish historical-hash, ALT, durable-nonce or public-RPC parity.

Verified12source,16raw and two summary members against the sealed manifest and evidence Git; all2,315 tracked source images match execution Git before/after. All15 tool/cache/IDL/ELF inputs and the167,751,488-byte host executable match retained hashes. The three admitted ELF inputs were included at compilation but neither selected bare-bank test invokes the Coremine programs. No SBF rebuild, Node client, proof/miner or epoch journey ran.

Manifest SHA-256: `b455f62561182d2e93a58e5b696c97a7b2ee8549196be04937587517877684db`. Full raw/review pins are in JSON. The preparation-only `KeyError: evidence_head` preceded any target launch and remains preserved, alongside earlier feature/signer adverse records.

Numeric fees/CU/rent were not printed: no measured cost or saving is accepted. Genuine both-token start/seed, recovery, early expired-hash replacement, full worker/mining windows/shared supply and full currency/native/live/public qualification remain open. Existing provider/continuous/external-RPC/native/public holds are unchanged; this receipt supplies no execution or publication authority.

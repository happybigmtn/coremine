# Vesting differential interface (economy/run.bend)

Binding (G and FV rulings, 2026-10-26). The spec that implements it lands in a later commit.

- Source pin: Coremine 296bf542cb7ed14d65ad94f633ad43ecc8b49ec0 (solana/programs/solana/src/emission.rs).
  Executed binary: v1.1.0-devnet 3259630 (mining sha256 4d52ac1bcb26ec8dad2350df882c262fc4ed757a661e8725ec8be2691595ef51).
- Command: `bend economy/run.bend economy/cases.jsonl` (Bend 2.0.39). Entry: main in economy/run.bend.
- cases.jsonl first line: {"schema":"bend-vesting/1","coremine":"296bf542cb7ed14d65ad94f633ad43ecc8b49ec0","binary":"v1.1.0-devnet 3259630"}
  It produces no output. The first output line is {"coremine":"296bf542cb7ed14d65ad94f633ad43ecc8b49ec0"},
  then one line per case, in order.

Input: {"id"?:string,"mined_public":U,"public_alloc":U,"team_alloc":U,"claimed":U,"shares":[B,...]}
Output: {"id"?,"vested_team":U,"claimable":U,"vested_shares":[U,...],"kept_vested":U}
Refused: {"id"?,"refused":"<Name>"}

- U: u64 as a JSON string of decimal digits (no sign, point, exponent or leading zero except "0";
  at most "18446744073709551615").
- B: basis points of the team half, a plain JSON integer. shares lists supporters only; the team's
  kept share is 10000 minus their sum.
- Key order as listed, no spaces. "id" is optional and echoed first when given, including on
  Malformed when the line parses as an object with a string id.

Rule, with exact arithmetic (no wrap):
- vested_team = floor(mined_public * team_alloc / public_alloc). Under T = P this is mined_public.
- vested_shares[i] = floor(vested_team * shares[i] / 10000).
- kept_vested = vested_team - sum(vested_shares). The parts sum to vested_team exactly.
- claimable = vested_team - claimed.

Refusal check order:
1. Malformed: the line or a field breaks the encoding, or a shares entry is not an integer.
2. ZeroAlloc: public_alloc is "0".
3. MinedAboveAlloc: mined_public > public_alloc.
4. TeamNotPublic: team_alloc != public_alloc.
5. KeptOutOfRange: a shares entry outside 0..10000, supporters summing over 10000, or a kept share
   outside Vest.kept_min_bp..Vest.kept_max_bp (2000..4000, provisional pending G).
6. OverClaim: claimed > vested_team.

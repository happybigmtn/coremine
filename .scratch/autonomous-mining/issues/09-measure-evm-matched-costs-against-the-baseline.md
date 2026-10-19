# 09: Measure EVM matched costs against the baseline

**What to build:** The matched-cost fixture (branch coremine/evm-matched-cost-artifact-capture-20261019, 080909d on 8fceb80) is rebased onto main, re-pinned, run, and reports the per-epoch cost of current CoreMine versus the baseline on the same snapshot and proof, with a break-even (statements 40–41).

**Blocked by:** None (can start immediately)

**Status:** done

**Size:** S–M

- [x] The fixture runs on main and its byte-equality checks pass after re-pinning
- [x] A dated cost report states gas per epoch for both and the break-even
- [x] The two source branches are deleted after integration

**Resolution (2026-10-19):** The EVM matched-cost fixture and a dated per-epoch cost report (evidence/evm/matched-cost/2026-10-19-report.md and summary JSON) landed on main in merge 7e491c2: claim deltas are +1824 gas (PRRP) and +1786 (COPR), deployment delta -6058, break-even 0 epochs. On merged main, `COREMINE_MATCHED_COST=1 ... CounterfactualNativeCosts` passed (exit 0, 42s) and the default `tests.test_coremine_native` run passed (IndependentNativeJourneys ok, fixture skipped). Both source branches (coremine/evm-matched-cost-source-20261018, coremine/evm-matched-cost-artifact-capture-20261019) were deleted after the merge.

**Follow-ups:**
- The older evidence in evidence/evm/matched-cost-source and evidence/evm/matched-cost-artifact-capture still says UNRUN, describes the old process (proposal.md requires Root to supply COREMINE_COST_BASELINE_ROOT), and its manifests pin stale test hashes and list coremine/configuration.py as required-unchanged. Keep them as historical records, but add a one-line note in the new report or a README saying they are superseded by evidence/evm/matched-cost/.
- Provenance gap: the summary JSON and report cite candidate_head 15325e8, but the summary output and in-repo baseline extraction exist only in 4e9de2d, so the summary came from a dirty tree. The gas figures are still valid because the CoreMine bytes are the same. The fixture records `git rev-parse HEAD` with no dirty-tree flag; add one.
- Owner statement 40: the helper change trims only about 0.2% of claim gas. The real drivers are prove (about 540k gas, modexp verification), collect (about 242k) and the shared advances (about 241k). Any meaningful reduction needs a separate ticket that targets those.
- Coverage: the fixture measures only zero-tip single proofs. It does not cover batch or paid proofs (proveMany, collectMany), live base fees, or Solana costs.
- Test cleanup: the compatibility() baseline-vs-BASE blob assertions are tautological unless COREMINE_COST_BASELINE_ROOT is supplied. The ls-tree pathspec 'contracts/perp/configurations' appears to match nothing. The break-even expression and the per-branch gas sum are duplicated. The test method is about 160 lines. `a`/`b` should get clearer names, and `from eth_utils import keccak` is imported inside the method.
- Wording: the ticket said "rebased onto main", but the fixture was merged (15325e8). The result is equivalent because the merge-base was main's tip.

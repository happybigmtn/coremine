# Standards self-audit

`standards-self-audit.json` preserves raw lizard1.24.1 diagnostics. Its Rust reader counts
straight-line `?` propagation and misreads braces inside macros. It is diagnostic only.
The first private tree-sitter0.26 traversal crashed; pinning private tree-sitter0.25.2
resolved it. This tooling does not modify project dependencies or source.

`standards_ast_audit.py`, `standards-ast-audit.json` and its log use actual Rust function
spans, excluding string/macro text. Authored complexity counts1 plus explicit if/loop,
match alternatives and &&/||. Straight-line `?` is excluded per coordinator interpretation.
Manual inspection agrees with these decisions for the new carry/model/journal helpers.
All changed real functions have≤100 physical lines; all added Rust source lines≤100chars.
The recovered sync_carry logic was reduced9→8 by extracting actual forfeiture cleanup;
the reachability fixture uses data membership for superseded model IDs, complexity9→8.

Inherited exhaustive dispatch tables remain above8 and are explicitly referred for
independent standards review, not reported as new business-logic compliance:

| Function | Base | Candidate | Change |
|---|---:|---:|---|
| EconomicEvent::kind |20|22|Two required carry event names|
| LedgerState::apply |20|22|Two required carry event handlers|
| quote::games::model_id |11|11|Lightning constant changes to v2|
| economy_custody::mutate test dispatcher |19|21|Two carry variants in exhaustive mutation map|

The base/candidate dispatcher counts include every match alternative. These additions
retain the repository's existing exhaustive mapping pattern; no domain enum wildcard is
introduced. No exception is inferred for new or conceptually changed business logic.

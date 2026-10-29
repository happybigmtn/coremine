# Blackjack Double: independent committed admission review

Reviewed 2026-10-13, offline. The retained full native campaign is bound to committed source **`1b1d245b85dc90be4a123596956114c65f167fec`** and binary **`6ab579e9b04cdc9c1ce70a2a2e24e249bffdbefc0b1a288d685b145bd7bbda17`**. The scoped increment passes the checks below. This is committed-source and retained native evidence admission, not full reference-game parity or a remote-push claim. No Cargo, process, browser or source/ledger/Git mutation was performed; only this report was written.

## Independent identity verification

I read all **177** guarded files from Git blobs at the full source commit with `git cat-file --batch`, hashed their exact contents with SHA256, and compared each with both its working-tree bytes and the retained [inputs-before.json](../../../research/evidence/terminal/blackjack-double-journey-v1/inputs-before.json). Every comparison matches. The index's guarded-file map is identical. Recomputing its sorted-map digest gives **`cf69627f26a75961e13da45270a23b1166bbe05ee814eb1612403e389ad9d881`**; independently hashing the actual executable gives the binary hash above.

The owner's [git-input-binding.json](../../../research/evidence/terminal/blackjack-double-journey-v1/git-input-binding.json), SHA `29ee2768dd3107b9732f440aa1c84d1220fed22d72365a799ffd77f99ee79430`, records the same full commit, count, input digest and binary. These were verified from Git and current bytes independently of that document's assertions. The historical producer `candidate-before.json` correctly retains its precommit “uncommitted” label. The public index subsequently adds `validated_source_git_sha` and177 checked Git blobs without rewriting producer history.

The [validation index](../index.json) inspected for this review has SHA **`d1d645cc04097c07888ad3976faa8e0bcda3684a7d12b5b67dfa30e65b31eb46`**. This identifies the inspected metadata snapshot; adding this review or later push metadata can change its hash without changing guarded source inputs or binary. No such future metadata or remote state is certified here.

## Full retained native campaign

- **160 named tests:** independently counted160 literal `test … ok` lines and160 total passing footer counts, with zero failures, ignored/measured/filtered tests. The retained full Cargo test log SHA is `b0fa88c440a3b3c87ab45136a71863ab5ac2e5935fdf9789996c6f3e4311911e`. The ordinary Double keyboard test and all three rendered-cell arrival tests are present and pass. The retained Clippy/build command entries exit0 and their actual logs match indexed SHA256 values `7dbcaf2b2bd9fbcec430c9c5112d110e922b6a8986d8eb0549852a6e67372d30` and `8c233a54790c4800d3dd585436af679aa838da259bfdb129412e2d51cdb75cdc`.
- **56 installed-REA process records:** independently read every indexed private record, checked its actual file hash, selected/executable/manifest binary identity, scenario parameters, events, exit, nonempty frame count, truncation and owned cleanup. All56 match. All identify installed REA6.2.0; together they contain **15,666 actual rendered frames**. Every record exits0 with reason`exited`, no truncation, owned process group`verified` and temporary root`removed`. Parameter comparison uses the committed guarded scenarios, with only the documented campaign-specific `XDG_CONFIG_HOME` directory substitution and REA-added default fields; no bet/fixture/event/argument mismatch was accepted.
- **286 semantic frame checks:** extracted only the read-only predicate section of the committed indexer and evaluated it against the retained actual rendered frames. This runs no executable or capture and writes nothing. All286 checks reproduce successfully, including the exact indexed witness timestamps, and the resulting check list equals the public index. Its additional privacy assertions also pass. These are native text/state obligations; they do not independently certify every color or reference animation.
- **48 independent kernel-PTY cases:** checked the actual cleanup JSON hash `1a0d42ce93395cbf39590ae974ad9827aad37afe7ff5642ba882b2a602e96a14`, binary/lock identity,48 distinct game-ending entries, all observer checks, exit0 and each retained raw stdout hash. There are12 games/screens (all11 clients plus selector) × quit/Ctrl-C/SIGINT/SIGTERM. Actual stdout contains alternate-screen enter/leave and mouse enable/disable in every case. Termios restoration is the retained kernel-PTY observer's measured result; this reviewer did not rerun its experiment.
- **Theme persistence and CLI override:** retained retro preferences and the fresh restart SVG match indexed hashes, with the actual Mod Retro background `#110c1e`. The separate CLI-confirm process identifies `--theme casino`, selects Casino in its actual theme-menu frames, and its isolated persisted preference becomesCasino. Both theme process records are included in the56 parameter/exit checks.

Sixteen REA records retain `unverified_processes` entries caused by failed ambient `/proc/.../environ` reads. Their identities are not established by those entries. The inspected records still verify their owned groups, and all48 separately measured PTY cases pass. This review does not upgrade that to a claim about every ambient process. Executable path identity checks and before/after hashes are also not atomic executing-image hashing; the index states this limitation.

## Double presentation and evidence boundary

The four corrected Double process records total874 rendered frames and are independently color-reviewed in [compact-card-arrival-presentation-review.md](compact-card-arrival-presentation-review.md), SHA `c30831db0b2b640e538a77047a99038fd2c35d015ef64f4e7f24003364f1b676`. Actual compact and wide normal opening9♦ fades towardRED while old2♥ staysRED; later9♣ fades towardWHITE while both earlier red cards stayRED. Effects expire and reduced-motion stable suit colors remain correct. No future player draw or dealer-hole/later card is published before confirmation. Additional principal, final gross/net/balance, native readiness, local repeat/undo and finite replay checks pass.

The source-wallet contradiction remains explicit: two100c debits and two200c provider return rows reconcile100200c, but the ordinary browser ready-visible wallet reverts to100000c. Native retains100200c. This is a documented financial adaptation, not stable restored-wallet parity. The captured actual seat3/hand4 was adopted after an intended-seat miss; exact intended-target mapping stays open. The native queue, per-face fades, reveal gates, aggregate settlement and local repeat/undo remain terminal adaptations or local evidence. Reduced motion completes immediately rather than preserving the staged added-principal message and reveal.

The predecessor negative-test/provenance-path and compact-color/pulse failures remain preserved separately. The unchanged predecessor [presentation review](blackjack-double-presentation-review.md), SHA `6c5ba8f36a19712c98388372ada12875d2a801e3d988c4b54287f8c3299fd341`, describes the older38d8… binary; its actual records are under `before-compact-card-fix/`. Its accounting passes are not substituted for the corrected candidate's new records.

## Precisely scoped ordinary closures

I compared the committed Blackjack ledger with the source commit's parent. Exactly **four** case IDs change `capture` fromopen toverified:

- `bj.targets.hand-4.main.enablement`
- `bj.targets.hand-4.main.single-chip-debit`
- `bj.main-outcomes.hand-4.main.win`
- `bj.transitions.active-hand.double-win`

No other ordinary case changes capture status. The266-case ledger now has **15** evidence-bound ordinary cases and **251** open cases. Completed ordinary journeys remain **two**, not three; the Double wallet exception remains unresolved. The binder's allowlist agrees with those four changes. Complete first-win/restored-wallet journeys, other seats/Double outcomes or limits, Split and Lightning Blackjack Double economics receive no inherited closure.

All11 catalog entries remain enabled with partial independent capture/specification and full native parity open. Engine integration/economics/onchain are deferred. This admission establishes the exact committed native increment and retained checks, while keeping ordinary capture completion, specification completion, terminal validation and engine integration separate.

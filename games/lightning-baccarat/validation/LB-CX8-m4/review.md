# LB-CX8 two-axis review

Reviewed implementation: `git diff 5c141e56cb...f4b9d96ca`, followed by a read-only review of
the guide-fixture wait and the separate Tab regression. Reviewers made no edits or Git changes.

## Standards

P3: `AGENTS.md` requires run logs under `games/<game>/validation/` or `research/`, while the
initial commits placed them under `.scratch/`. **Addressed:** all logs now reside in this
campaign's `logs/` directory. The required handback stays under `.scratch/`.

No actionable documented-standard breaches or baseline code smells were found in `Notes.tsx`,
the notes unit-test cleanup, or the Escape/Enter journey.

## Spec

P2: the ticket requires Help to receive Tab. The initial journey only checked that focus left
Notes, permitting focus to remain on the document body. The unchanged shell calls
`preventDefault()` for Tab while Help is open and provides no focus traversal there.

**Open:** `notes-help-tab.journey.ts` now requires focus inside Help after Tab. It remains an
ordinary failing test, without a skip, expected-failure marker, weakened assertion, or shell edit.
The handback is partial and requests the S6/S13 owner's resolution.

No other spec findings: Escape ordering, Enter activation, focus restoration, unchanged commands
and journal, and observer/listener cleanup are covered. No unasked source behavior was found.

Follow-up review confirmed that awaiting the guide fixture's startup quote preserves its existing
no-new-calls assertion, and that the separate red Tab test preserves the open acceptance.

Summary: Standards 1 P3 addressed; Spec 1 P2 open. This review establishes no full-game or visual
acceptance and authorizes no executable promotion.

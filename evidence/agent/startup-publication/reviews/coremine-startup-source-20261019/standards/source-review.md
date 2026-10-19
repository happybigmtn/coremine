# Standards: supplied startup-data Source

**CHANGES_REQUIRED; DATA NOT_RUN.** Reviewed four-path `d47389cf52e4e08125ff88471410efa550d7eab0` → `b79b2b60b40314db417c18d9589784bd579dec58`; evidence-only seal `4360c1f4985f3247941ec8b47066788b4171f96a`. Original review is preserved byte-exact under `version01`.

**P2 — STD-STARTUP-DATA-001: malformed configuration escapes refusal.** `validate_startup_data` delegates at `coremine/configuration.py:116` without checking modulus/root types. JSON null/number/list reaches inherited `.removeprefix()` calls at59/62, raising `AttributeError`; the catch at159 excludes it. These inputs therefore escape deterministic `invalid_manifest`, not-ready/pending output. Add boundary type checks and adversarial control definitions for both fields.

**P2 — STD-STARTUP-DATA-003: legacy file-format acceptance broadens.** At27–33, `load` now delegates through unconditional `dict(configuration)`. A complete JSON array of key/value pairs becomes an accepted mapping; the old parsed-array string indexing rejected it. Funds identified this regression; independently inspected old/new call chains confirm it statically. Preserve object-only configuration input and define rejection controls through both file loading and the extracted validator. Extracted-body AST identity does not establish input-domain compatibility. Neither P2 was executed by this reviewer.

**P3 — STD-STARTUP-DATA-002, documented TypeScript style:** `native-client.ts:146` uses `[] as string[]`; the applicable Solana `TYPESCRIPT.md` requires `Array<T>`. Use `Array<string>`. This is neither a compiler defect nor a Fowler heuristic.

The remaining reduced boundary is coherent: exact field inventories, independent-native/client-program support, canonical accounts/code hashes, existing integer/unit conversion, full64 rounds and signed64 bounds, positive fee caps, and balance≥refundable deposits/rent+reserve+lifecycle fees with overflow checks. Directory0700/non-symlink/owner checks concern supplied metadata only. Structured returns contain fixed codes and always remain `ready_to_mine:false`/`runtime_admission:pending`, without input/exception echoes.

Verified manifest, four Git images and five unchanged pins. Five other Python functions and the extracted validation body are AST-exact; old test class is preserved. Removing the added pure TypeScript function/import restores prior client bytes. All eight new test definitions and TS compilation are UNRUN; affected malformed-type/object-format controls are absent.

Owner42/ticket254’s durable entrypoint, authentic work, runtime admission, signer consent, lifecycle recovery, funds/fees and private-state checks remain unfinished. Solana/TypeScript and canonical standards apply within this Source-only review. No execution, compiler, worker, RPC, keys, signing, deployment or public authority follows; all original provider/continuous/live/native holds remain.

**Affected C Source CLEAR; retained focused DATA CLEAR. No blocking findings. The full Python gate is pending and is not accepted by this report.**

Base `7d39d89ae3aafd6ebb491352356b5dffc65cab85`; Source `ffb80db1372f869627291232f03661573ed2e5ef`; focused evidence `0625f4fc8e6d2946e161232e44325205ed4a435c`. Manifest `evidence/solana/native-paid-tip-c/manifest.json` SHA-256 `8f80b79744688417afd31a538bbcdcc4bc53c63d5d370996ce7064869ba7678b`: all three Source and eight raw hashes verified against immutable objects. Dirty TypeScript successor excluded.

Against mining §§3.5–3.7, `miner.c:1022–1034,1130–1150` encodes the published Rust/TS native commitment exactly: domain tag, full work fingerprint, big-endian32 tip, presence byte and full32 payee. Absence differs from explicit all-zero System address. Positive tips require an explicit supplied budget, tip≤budget and both amounts≤u64; strict decimal/hex parsers reject malformed values. Existing zero-tip bytes/output, EVM20 semantics and all64 native primality rounds remain. Buffers accommodate the longer payee.

Only public terms and the commitment are emitted before the unchanged release guard (`:1152–1169`); result/fingerprint, prime/hint and proof follow the existing local-clock and caller-supplied boundary-report decision. The C worker does not authenticate RPC finality or discover the actual deployment budget. Its caller retains those obligations.

Saved-value identity still binds the immutable mathematical statement and spacing; tip/payee changes intentionally reuse identical private work while changing the commitment. Durable journey terms must be bound separately by the eventual client. Checkpoint permissions, proof arithmetic and domain partitioning are unchanged.

Exact preimage `f56f804` retains two tests/four distinguishing failures. Corrected seven-test evidence covers independent Python proof/commitment parity, interrupted restart, withholding, tagged routes and u64/cap refusal, including the maximum u64 case. Raw unittest duration is1.064s; command elapsed is1.242s/exit0. One negative-test name was corrected after that run; byte comparison confirms its three assertions and all other test content are unchanged. The evidence does not establish a new full-suite, onchain paid-client or live-window result.

No reviewer execution occurred. Existing full-native/shared/public requirements, original failures/refusal and continuous/live/window/external/RPC/123/238/SERVER/211 holds remain unchanged. Full-suite results require a separate terminal DATA disposition.

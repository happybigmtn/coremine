# Finite native epoch caller: local IPC result

Implementation `b764300` was tested at `3a7642b`. Runtime evidence `d29f6f1` and its wording clarification `8b5f84f` remain in history. Both original Standards and funds reviewers cleared the affected source and bounded results; eight exact receipts are included. All 349 files outside the evidence directory match the tested descendant.

The configured TypeScript check passed in 0.427 seconds. The offline host command passed both token-program bootstrap tests in 13.171 seconds, with 22 older tests filtered out. Each control creates a currency and calls the actual finite epoch API to start and seed an epoch. Mine and Token Gate programs were invoked in the local SVM; the included advance proxy was unused. No SBF rebuild, miner, proof or older journey ran.

Four committed-response process kills and recoveries, finalized-read fences, seed/domain checks, sequential idempotence and six refusals before signing passed. Recovery is supported by the passing assertions; temporary journals were not separately archived. Six retained transaction records independently reconcile payer balances. Per token, fees consumed 15,000 lamports and rent held 8,178,800 lamports:

| Action | Held rent, lamports | Packet bytes | Classic / Token Extensions CU |
| --- | ---: | ---: | ---: |
| Currency setup | 6,146,800 | 836 | 20,528 / 20,247 |
| Epoch start | 2,032,000 | 374 | 6,385 / 6,719 |
| Seed | 0 | 330 | 4,598 / 4,598 |

The epoch account is 272 bytes. These are local bootstrap observations; rent was not refunded. They establish neither full claim cost, savings nor live fees or inclusion.

Source, 19 mapped inputs and 4,155 cached files stayed fixed. `raw-map.json` resolves three whitespace-bearing records to lossless gzip files; decode them before checking the unchanged manifests. Original evidence and the corrected execution-scope wording remain preserved.

Clock, slot history and finality are controlled bank inputs. Early expired-hash replacement, simultaneous-start races, later epochs, the complete durable agent worker, both-chain lifecycle cost, shared supply, live windows, public deployment and PRRP pinning remain unfinished. No required operator coordinator, API or aggregator is introduced. Root alone publishes; no provider exception or new execution authority follows.

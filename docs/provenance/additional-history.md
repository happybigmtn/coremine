# Additional runtime dependency history

A genuine local mine/commit/prove/collect run reached a dynamic import of
`perp_services.private_keys` which static top-level import extraction had missed.
The original failure is retained in `evidence/extraction/native-journey.stderr`.
The affected seven tests pass after adding the existing private-file signer.

The helper's original path-only patches were imported with `git format-patch
--stdout --root da870b9 -- perp_services/private_keys.py` and `git am`:

| Original source commit | Coremine descendant |
| --- | --- |
| `5edf7d2779a30b0ee42a6e4333ce3ed86da9f3d1` | `b6e862c` |
| `9eefc03809311383ba0574e9d5412c3bd9a3ba13` | `10b90336ba3f1942bc722a15187821e981c2f921` |

Only that Python source path was imported, without other paths from those
commits. Its final bytes match the original Main baseline. No keys or account
files are included. The helper validates an explicitly supplied owned0600,
single-link plain file. The lifecycle fixture uses fresh synthetic local keys.

## Complete-suite mining dependency closure

The full standalone suite at331f87d retained in `evidence/extraction/full-python-331f87d.*` exposed these omitted runtime/fixture inputs. Original path-only history was imported without changing the extracted baseline history. The already-present entry fixture builder was excluded from replay. No unrelated paths from these commits were imported.

- `scripts/perp_miner_pace.py`
- `scripts/perp_many_items_gas_test_proofs.py`
- `tests/fixtures/perp/observe_emulated_benchmark.py`
- `docs/research/perp-expansion/miner-artifacts/manifest.json`

| Original source commit | Coremine descendant |
| --- | --- |
| `40626c7069083a02e696617d07fbb28df6a11524` | `64ba60d6d8eb6b17752ff0827ef9faf5c43d4417` |
| `60205a59b3cfd56de48a0a303a79d8b7b074d374` | `bd9aa5c261eb087e1c98f8dcfdb0a4556537bd96` |
| `4b5afabfb8ec201d82b8cb7f2cd6c2e907dc530d` | `6bf86184a8bf76a454312182b1ed0b262bbfd97a` |
| `de5621cc29e4b854107310b62c38f1dc8903170e` | `9497d1f96437e9e5a3a15a2587d39ed148c6c3ab` |
| `93d796c570a649c7f48e89c8c9f3f3cb2f79ceea` | `0102256d1aca883a4920976f730600fa439cdf7d` |
| `634945fedd550ab83eee8eacdcb368384c65ff5f` | `3956a508b77d9f30b68915b7776083433c4e8aac` |

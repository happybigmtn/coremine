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

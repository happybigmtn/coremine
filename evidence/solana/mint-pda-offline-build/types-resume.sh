#!/usr/bin/bash
set -eu
cd /home/r/Projects/coremine-native-mint-pda-offline-build-20261017/solana
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
export CARGO_NET_OFFLINE=true
TIMEFORMAT='elapsed_seconds=%R'
set +e
{ time npm --offline run check > ../evidence/solana/mint-pda-offline-build/types.stdout 2> ../evidence/solana/mint-pda-offline-build/types.stderr; } 2> ../evidence/solana/mint-pda-offline-build/types.meta
result=$?
printf 'exit=%s\n' "$result" >> ../evidence/solana/mint-pda-offline-build/types.meta
exit "$result"

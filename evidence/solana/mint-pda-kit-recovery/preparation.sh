# Isolated owned local test preparation; no network listener or real wallet.
# Copy exact sealed fixture bytes, preserving the original checked runtime inputs.
cp /home/r/Projects/coremine-native-mint-pda-local-validation-20261017/solana/target/deploy/solana.so solana/target/deploy/solana.so
cp /home/r/Projects/coremine-native-mint-pda-local-validation-20261017/solana/target/deploy/coremine_token_gate.so solana/target/deploy/coremine_token_gate.so
# Host dependency caches were reflink-copied into the isolated target/debug cache.
# Existing native_client.rs invokes make -s -C perp_miner once for its synthetic fixture.

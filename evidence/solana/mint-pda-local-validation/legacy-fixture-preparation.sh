# Retained exact local preparation; commands are not a public upgrade procedure.
mkdir -p solana/target/legacy-ba87
cp /home/r/Projects/coremine-native-token-gate-auth-20261017/solana/target/deploy/solana.so solana/target/legacy-ba87/solana.so
cp /home/r/Projects/coremine-native-token-gate-auth-20261017/solana/target/deploy/coremine_token_gate.so solana/target/legacy-ba87/coremine_token_gate.so
git show ba87dc0a7a941d4aad0fe440489c2e64e4a8af38:solana/idl/coremine.json > solana/target/legacy-ba87/coremine.json

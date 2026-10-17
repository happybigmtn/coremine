import {
  getAddressEncoder,
  getProgramDerivedAddress,
  type Address,
} from "@solana/kit";

// Initialization-only v2 address derivation; no RPC, wallet or transaction path.
// Must match MINT_SEED_V2 and the Gate's complete mint constraint.
export async function deriveNativeMintV2(
  currency: Address,
  genesis: Uint8Array,
  tokenGateProgram: Address,
): Promise<Address> {
  if (genesis.length !== 32)
    throw new Error("Native mint genesis must contain exactly 32 bytes");
  return (
    await getProgramDerivedAddress({
      programAddress: tokenGateProgram,
      seeds: [
        new TextEncoder().encode("native-mint-v2"),
        getAddressEncoder().encode(currency),
        genesis,
      ],
    })
  )[0];
}

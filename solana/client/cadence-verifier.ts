import { Point, verifyAsync } from "@noble/ed25519";
import { getBase58Decoder, getBase58Encoder, type Address } from "@solana/kit";

const GROUP_ORDER = (1n << 252n) + 27742317777372353535851937790883648493n;

export async function verifyCadenceSignature(message: string, signature: string, signer: Address): Promise<void> {
  const bytes = new Uint8Array(getBase58Encoder().encode(signature));
  if (bytes.length !== 64 || getBase58Decoder().decode(bytes) !== signature) throw new Error("noncanonical cadence signature");
  const publicKey = new Uint8Array(getBase58Encoder().encode(signer));
  let scalar = 0n;
  for (let i = 63; i >= 32; i--) scalar = scalar * 256n + BigInt(bytes[i]!);
  if (scalar >= GROUP_ORDER) throw new Error("noncanonical cadence signature scalar");
  try {
    if (Point.fromBytes(publicKey, false).isSmallOrder()
      || Point.fromBytes(bytes.subarray(0, 32), false).isSmallOrder()) {
      throw new Error("small-order cadence signature point");
    }
  } catch (error) {
    throw new Error("invalid cadence signature point", { cause: error });
  }
  if (!await verifyAsync(bytes, new TextEncoder().encode(message), publicKey, { zip215: false }))
    throw new Error("invalid cadence signature");
}

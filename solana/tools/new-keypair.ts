// Writes a new Solana CLI keypair file (a 64-byte JSON array) private to this user, for a
// host without the Solana CLI, and prints only its public key. It refuses to overwrite a
// file. With --public-key it prints the public key of an existing keypair file.
//
//   new-keypair.ts <path>
//   new-keypair.ts --public-key <path>
import { generateKeyPairSync } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { createKeyPairSignerFromBytes } from "@solana/kit";

const [first, second] = process.argv.slice(2);
const path = first === "--public-key" ? second : first;
if (!path || process.argv.length !== (first === "--public-key" ? 4 : 3)) {
  process.stderr.write("usage: new-keypair.ts [--public-key] <path>\n");
  process.exit(2);
}
let bytes: Array<number>;
if (first === "--public-key") {
  bytes = JSON.parse(await readFile(path, "utf8")) as Array<number>;
} else {
  const jwk = generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" });
  bytes = [...Buffer.from(jwk.d!, "base64url"), ...Buffer.from(jwk.x!, "base64url")];
  try {
    await writeFile(path, JSON.stringify(bytes), { mode: 0o600, flag: "wx" });
  } catch {
    process.stderr.write(`${path} exists or cannot be written; nothing was changed\n`);
    process.exit(2);
  }
}
process.stdout.write(`${(await createKeyPairSignerFromBytes(Uint8Array.from(bytes))).address}\n`);

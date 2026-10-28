import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { verifyAsync } from "@noble/ed25519";
import { address, getBase58Decoder } from "@solana/kit";
import { verifyCadenceSignature } from "../client/cadence-verifier.js";

const vectors = JSON.parse(await readFile(new URL("./cadence-verifier-vectors.json", import.meta.url), "utf8")) as {
  message: string;
  signatures: Array<{ name: string; publicKey: string; signature: string; defaultZip215Accepts?: boolean; zip215FalseAccepts?: boolean }>;
  records: string[];
};
const hex = (value: string) => Uint8Array.from(Buffer.from(value, "hex"));
const base58 = (value: Uint8Array) => getBase58Decoder().decode(value);

test("shared strict Ed25519 vectors reject small-order A/R and noncanonical S", async () => {
  assert.deepEqual(vectors.records, ["non-ASCII", "Claims per day: 96", "Previous revision overflow",
    "mixed devnet/mainnet Network and Genesis rows"]);
  for (const vector of vectors.signatures) {
    const message = new TextEncoder().encode(vectors.message);
    const publicKey = hex(vector.publicKey), signature = hex(vector.signature);
    await assert.rejects(verifyCadenceSignature(vectors.message, base58(signature), address(base58(publicKey))), vector.name);
    if (vector.zip215FalseAccepts) {
      assert.equal(await verifyAsync(signature, message, publicKey, { zip215: false }), true,
        `${vector.name}: explicit small-order R rejection is required`);
    }
    if (vector.defaultZip215Accepts) {
      assert.equal(await verifyAsync(signature, message, publicKey), true, `${vector.name}: dropped zip215 option would pass`);
      assert.equal(await verifyAsync(signature, message, publicKey, {}), true);
      assert.equal(await verifyAsync(signature, message, publicKey, { zip215: undefined }), true);
    }
  }
});

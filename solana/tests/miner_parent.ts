// Dedicated child process for the actual parent-death lock regression.
import { readdir } from "node:fs/promises";
import { resolve, join } from "node:path";
import { pathToFileURL } from "node:url";
import { readFile } from "node:fs/promises";
import { address } from "@solana/kit";
const directory = process.argv[2];
const root = process.env.COREMINE_TEST_CLIENT_ROOT ?? resolve("client");
const { CheckpointStore } = (await import(
  pathToFileURL(join(root, "checkpoint.ts")).href
)) as typeof import("../client/checkpoint.js");
const { NativeMiner } = (await import(
  pathToFileURL(join(root, "miner.ts")).href
)) as typeof import("../client/miner.js");
const lease = await new CheckpointStore(directory).lock();
const vector = JSON.parse(
  await readFile(
    resolve("../docs/specs/perp-mining-vectors/vectors.json"),
    "utf8",
  ),
) as { modulus: { N: string } };
const values = join(directory, "values");
const miner = new NativeMiner(
  resolve("../perp_miner/build/perp-miner"),
  values,
  lease,
);
const running = miner.run({
  genesis: new Uint8Array(32).fill(7),
  program: address("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES"),
  currency: address("11111111111111111111111111111112"),
  recipient: address("11111111111111111111111111111113"),
  modulus: new Uint8Array(Buffer.from(vector.modulus.N.slice(2), "hex")),
  squarings: 1n << 22n,
  epoch: 1n,
  seed: new Uint8Array(32).fill(9),
});
for (let attempt = 0; attempt < 1000; attempt++) {
  try {
    if ((await readdir(values)).some((name) => name.endsWith(".values"))) {
      process.stdout.write("computing\n");
      break;
    }
  } catch (error) {
    if (
      !(error instanceof Error) ||
      !("code" in error) ||
      error.code !== "ENOENT"
    )
      throw error;
  }
  await new Promise((resolve) => setTimeout(resolve, 5));
}
await running;
await lease();

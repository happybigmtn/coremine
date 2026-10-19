// This command reads public configuration only and prints one unsigned instruction.
// It never opens a wallet, signs, sends, or calls an RPC endpoint.
import { readFile } from "node:fs/promises";
import { prepareNativeDeployment } from "../client/deployment.js";

try {
  if (process.argv.length !== 3)
    throw new Error(
      "Usage: npm run prepare:deployment -- path/to/public-profile.json",
    );
  const profile: unknown = JSON.parse(await readFile(process.argv[2], "utf8"));
  console.log(JSON.stringify(await prepareNativeDeployment(profile), null, 2));
} catch (thrown) {
  // In JS callers can throw anything; normalize diagnostics without losing Errors.
  const error =
    thrown instanceof Error
      ? thrown
      : new Error(`Non-Error thrown: ${String(thrown)}`);
  console.error(error.message);
  process.exitCode = 1;
}

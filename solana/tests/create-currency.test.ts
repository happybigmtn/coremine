// The founder's create-currency command refuses, before it signs anything, an edited
// artifact, a key that is not private or not the founder, another chain, and a currency
// that already exists. The successful send runs against a validator (localnet rehearsal).
import test from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { createKeyPairSignerFromBytes, generateKeyPair } from "@solana/kit";
import profile from "../configs/example-local-profile.json" with { type: "json" };
import { prepareNativeDeployment } from "../client/deployment.js";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));
const GENESIS = "US517G5965aydkZ46HS38QLi7UQiSojurfbQfKCELFx";

function createCurrency(argv: Array<string>) {
  return new Promise<{ code: number; output: Record<string, unknown> }>((resolve, reject) => {
    execFile(process.execPath, ["--import", "tsx", "tools/create-currency.ts", ...argv], { cwd: solana }, (error, stdout) => {
      if (error && typeof error.code !== "number") return reject(error);
      resolve({ code: error ? Number(error.code) : 0, output: JSON.parse(stdout) as Record<string, unknown> });
    });
  });
}

/** An endpoint that serves `genesis`, every getAccountInfo as `account`, and records every method. */
async function endpoint(genesis: string, account: unknown) {
  const methods: Array<string> = [];
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk: string) => { body += chunk; });
    request.on("end", () => {
      const { id, method } = JSON.parse(body) as { id: unknown; method: string };
      methods.push(method);
      const result = method === "getGenesisHash" ? genesis
        : method === "getAccountInfo" ? { context: { slot: 9 }, value: account } : undefined;
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify({ jsonrpc: "2.0", id, ...(result === undefined
        ? { error: { code: -32601, message: "Method not found" } } : { result }) }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return { url: `http://127.0.0.1:${(server.address() as { port: number }).port}`, methods,
    close: () => new Promise((done) => server.close(done)) };
}

async function founderKey(directory: string, name: string) {
  const key = await generateKeyPair(true);
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", key.privateKey));
  const publicKey = new Uint8Array(await crypto.subtle.exportKey("raw", key.publicKey));
  const bytes = Uint8Array.from([...pkcs8.slice(-32), ...publicKey]);
  const path = join(directory, name);
  await writeFile(path, JSON.stringify([...bytes]), { mode: 0o600 });
  return { path, address: (await createKeyPairSignerFromBytes(bytes)).address };
}

test("create-currency refuses before signing", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-create-currency-"));
  const sameChain = await endpoint(GENESIS, null);
  const otherChain = await endpoint("EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG", null);
  const existing = await endpoint(GENESIS, { owner: "11111111111111111111111111111111", executable: false,
    lamports: 1, space: 0, rentEpoch: 0, data: ["", "base64"] });
  try {
    const founder = await founderKey(directory, "founder.json");
    const stranger = await founderKey(directory, "stranger.json");
    const artifact = join(directory, "prepared.json");
    const prepared = await prepareNativeDeployment({ ...profile, founder: founder.address, genesis: GENESIS });
    await writeFile(artifact, JSON.stringify(prepared));
    const edited = join(directory, "edited.json");
    await writeFile(edited, JSON.stringify({ ...prepared, founder: stranger.address }));
    const loose = join(directory, "loose.json");
    await writeFile(loose, await readFile(founder.path));
    await chmod(loose, 0o644);
    const cases: Array<[Array<string>, string]> = [
      [["--artifact", artifact], "invalid_arguments"],
      [["--artifact", edited, "--keypair", founder.path, "--url", sameChain.url], "invalid_artifact"],
      [["--artifact", artifact, "--keypair", loose, "--url", sameChain.url], "keypair_permissions"],
      [["--artifact", artifact, "--keypair", stranger.path, "--url", sameChain.url], "founder_mismatch"],
      [["--artifact", artifact, "--keypair", founder.path, "--url", otherChain.url], "genesis_mismatch"],
      [["--artifact", artifact, "--keypair", founder.path, "--url", existing.url], "currency_exists"],
    ];
    for (const [argv, reason] of cases) {
      const { code, output } = await createCurrency(argv);
      assert.equal(code, 2, JSON.stringify(output));
      assert.equal(output.reason, reason, JSON.stringify(output));
    }
    for (const rpc of [sameChain, otherChain, existing])
      assert.ok(rpc.methods.every((method) => method === "getGenesisHash" || method === "getAccountInfo"),
        `nothing was sent: ${rpc.methods.join(" ")}`);
  } finally {
    await Promise.all([sameChain.close(), otherChain.close(), existing.close()]);
    await rm(directory, { recursive: true, force: true });
  }
});

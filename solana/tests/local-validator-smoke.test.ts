// The local validator smoke command's refusals: one JSON document, and nothing started or
// created. The smoke run itself needs solana-test-validator (npm run smoke:validator).
import test from "node:test";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { lstat, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";

const solana = dirname(dirname(fileURLToPath(import.meta.url)));

function smoke(argv: Array<string>, env: NodeJS.ProcessEnv = process.env) {
  return new Promise<{ code: number; output: Record<string, unknown> }>((resolve, reject) => {
    execFile(process.execPath, ["--import", "tsx", "tools/local-validator-smoke.ts", ...argv], { cwd: solana, env },
      (error, stdout) => {
        if (error && typeof error.code !== "number") return reject(error);
        assert.equal(stdout.trim().split("\n").length, 1, `one JSON document: ${stdout}`);
        resolve({ code: error ? Number(error.code) : 0, output: JSON.parse(stdout) as Record<string, unknown> });
      });
  });
}

test("smoke command refuses unsupported arguments", async () => {
  for (const argv of [["--epochs", "0"], ["--epochs", "two"], ["--ticks-per-slot", "65"], ["--rpc", "x"], ["extra"]]) {
    const { code, output } = await smoke(argv);
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.status, "refused");
    assert.equal(output.reason, "invalid_arguments");
  }
});

test("smoke command refuses without a validator and creates no work directory", async () => {
  const home = await mkdtemp(join(tmpdir(), "coremine-smoke-"));
  try {
    const workDirectory = join(home, "run");
    const { code, output } = await smoke(["--work-dir", workDirectory],
      { PATH: dirname(process.execPath), HOME: home });
    assert.equal(code, 2, JSON.stringify(output));
    assert.equal(output.status, "refused");
    assert.equal(output.reason, "validator_unavailable");
    await assert.rejects(lstat(workDirectory), { code: "ENOENT" });
  } finally { await rm(home, { recursive: true, force: true }); }
});

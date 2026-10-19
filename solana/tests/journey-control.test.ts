// SOURCE ONLY: proposed local command controls, UNRUN at authoring.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, writeFile, rm, symlink, chmod, lstat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { CheckpointStore } from "../client/checkpoint.js";
import { runNativeJourneyControlCommandV1 } from "../client/journey-control.js";

const binding = "a".repeat(64);
const refused = { version: 1, evidence: "local-checkpoint-only", ready_to_mine: false,
  error: "local_journey_control_refused" };
const invalid = { ...refused, error: "invalid_arguments" };
const args = (action: string, directory: string, kind = "direct") =>
  [action, "--directory", directory, "--binding", binding, "--kind", kind];
const state = { version: 1, binding, completedActions: ["private-action"],
  minimumContextSlot: "81", pending: { action: "private-action", signature: "private-signature",
    wireBase64: "private-wire", lastValidBlockHeight: "123" }, failure: "private-failure",
  proofData: "private-proof", recipientConsent: "private-consent" };

test("local command rejects missing, duplicate and unsupported arguments without creating a journey or echoing inputs", async () => {
  const parent = await mkdtemp(join(tmpdir(), "coremine-cli-args-"));
  const directory = join(parent, "private-not-created");
  try {
    for (const argv of [
      [], ["status"], args("stop", directory), args("status", directory, "bootstrap"),
      [...args("status", directory), "--directory", "private-extra"],
      [...args("status", directory), "--rpc", "private-endpoint"],
      [...args("status", directory), "extra-private-argument"],
      ["status", "--directory", directory, "--binding", binding],
    ]) {
      const result = await runNativeJourneyControlCommandV1(argv);
      assert.deepEqual(result, { exitCode: 2, output: invalid });
      assert.equal(JSON.stringify(result).includes("private-"), false);
    }
    await assert.rejects(lstat(directory), { code: "ENOENT" });
  } finally { await rm(parent, { recursive: true, force: true }); }
});

test("local command forwards each supported mining format and preserves exact pending/failure/fence data", async () => {
  for (const [kind, filename, marker] of [
    ["direct", "journey.json", undefined],
    ["paid-tip", "paid-tip-v1.json", "native-paid-tip-v1"],
    ["pda-paid-tip", "pda-paid-tip-v1.json", "native-pda-paid-tip-v1"],
    ["aggregate", "aggregate-v1.json", "native-aggregate-v1"],
  ] as const) {
    const directory = await mkdtemp(join(tmpdir(), "coremine-cli-format-"));
    try {
      const path = join(directory, filename);
      const original = { ...state, ...(marker ? { kind: marker } : {}),
        preservedExtension: { receipt: "private-receipt", position: "7" } };
      const bytes = JSON.stringify(original);
      await writeFile(path, bytes, { mode: 0o600 });
      const status = await runNativeJourneyControlCommandV1(args("status", directory, kind));
      assert.deepEqual(status, { exitCode: 0, output: {
        version: 1, kind, evidence: "local-checkpoint-only", paused: false,
        hasPendingTransaction: true, pendingMayStillLand: true, hasRetainedFailure: true,
        locallyCollected: false, completedActionCount: 1, minimumContextSlot: "81", ready_to_mine: false,
      } });
      assert.equal(await readFile(path, "utf8"), bytes);
      assert.equal(JSON.stringify(status).includes("private-"), false);
      assert.equal((await runNativeJourneyControlCommandV1(args("pause", directory, kind))).exitCode, 0);
      assert.deepEqual(JSON.parse(await readFile(path, "utf8")), { ...original, paused: true });
      assert.equal((await runNativeJourneyControlCommandV1(args("resume", directory, kind))).exitCode, 0);
      assert.equal(await readFile(path, "utf8"), bytes);
    } finally { await rm(directory, { recursive: true, force: true }); }
  }
});

test("local command returns a redacted refusal for busy, wrong-binding, missing and unsafe journals", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-cli-refuse-"));
  try {
    const path = join(directory, "journey.json"), bytes = JSON.stringify(state);
    await writeFile(path, bytes, { mode: 0o600 });
    const store = new CheckpointStore(directory), release = await store.lock();
    try {
      assert.deepEqual(await runNativeJourneyControlCommandV1(args("pause", directory)), { exitCode: 1, output: refused });
    } finally { await release(); }
    const wrongBinding = args("pause", directory); wrongBinding[4] = "b".repeat(64);
    assert.deepEqual(await runNativeJourneyControlCommandV1(wrongBinding), { exitCode: 1, output: refused });
    assert.equal(await readFile(path, "utf8"), bytes);
    await chmod(path, 0o644);
    assert.deepEqual(await runNativeJourneyControlCommandV1(args("pause", directory)), { exitCode: 1, output: refused });
    await chmod(path, 0o600);
    const link = join(directory, "private-link"); await symlink(directory, link);
    assert.deepEqual(await runNativeJourneyControlCommandV1(args("status", link)), { exitCode: 1, output: refused });
    assert.equal(await readFile(path, "utf8"), bytes);
    await rm(path);
    assert.deepEqual(await runNativeJourneyControlCommandV1(args("status", directory)), { exitCode: 1, output: refused });
    await assert.rejects(lstat(path), { code: "ENOENT" });
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("actual finite command emits one JSON line with matching process status and redacted errors", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-cli-process-"));
  const execute = promisify(execFile);
  const command = fileURLToPath(new URL("../client/journey-control.ts", import.meta.url));
  const cwd = fileURLToPath(new URL("..", import.meta.url));
  const options = { cwd, timeout: 5000, maxBuffer: 65536, encoding: "utf8" } as const;
  try {
    const path = join(directory, "journey.json"), bytes = JSON.stringify(state);
    await writeFile(path, bytes, { mode: 0o600 });
    for (const action of ["status", "pause", "resume"]) {
      const result = await execute(process.execPath, ["--import", "tsx", command, ...args(action, directory)], options);
      assert.equal(result.stderr, "");
      assert.equal(result.stdout.trim().split("\n").length, 1);
      const output: unknown = JSON.parse(result.stdout);
      assert.ok(typeof output === "object" && output !== null && "paused" in output);
      assert.equal(output.paused, action === "pause");
      assert.ok("pendingMayStillLand" in output && output.pendingMayStillLand === true);
      assert.ok("ready_to_mine" in output && output.ready_to_mine === false);
      assert.equal(result.stdout.includes("private-"), false);
    }
    assert.equal(await readFile(path, "utf8"), bytes);
    for (const [argv, code, output] of [
      [[...args("status", directory), "--unknown", "private-extra"], 2, invalid],
      [args("status", join(directory, "private-missing")), 1, refused],
    ] as const) {
      await assert.rejects(execute(process.execPath, ["--import", "tsx", command, ...argv], options), (error: unknown) => {
        assert.ok(error instanceof Error);
        assert.equal(Reflect.get(error, "code"), code);
        assert.equal(Reflect.get(error, "stderr"), "");
        const stdout: unknown = Reflect.get(error, "stdout"); assert.equal(typeof stdout, "string");
        assert.ok(typeof stdout === "string");
        assert.equal(stdout.trim().split("\n").length, 1);
        assert.deepEqual(JSON.parse(stdout), output);
        return true;
      });
    }
  } finally { await rm(directory, { recursive: true, force: true }); }
});

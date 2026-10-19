// SOURCE ONLY: caller-policy API refusals; these are not program/SVM acceptance.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm, lstat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createNoopSigner, createSolanaRpcFromTransport } from "@solana/kit";
import { PROGRAM, stepNativeEpochV1, type NativeEpochStepOptionsV1 } from "../client/native-client.js";

test("epoch policy refuses before chain reads, signing or journal creation", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-epoch-policy-"));
  let requests = 0;
  const rpc = createSolanaRpcFromTransport(async () => { requests += 1; throw new Error("unexpected transport use"); });
  try {
    const options: NativeEpochStepOptionsV1 = {
      rpc, signer: createNoopSigner(PROGRAM), currency: PROGRAM, expectedGenesis: PROGRAM,
      directory: join(directory, "not-created"), maximumPriorityMicroLamports: 0n,
      maximumTransactionFeeLamports: 5001n, maximumEpochRentLamports: 10000000n, balanceReserveLamports: 1n,
    };
    const invalid: Array<Partial<NativeEpochStepOptionsV1>> = [
      { maximumPriorityMicroLamports: -1n }, { maximumPriorityMicroLamports: 1n << 64n },
      { maximumTransactionFeeLamports: 0n }, { maximumTransactionFeeLamports: 1n << 64n },
      { maximumEpochRentLamports: -1n }, { balanceReserveLamports: 1n << 64n },
      { expectedGenesis: "not-a-genesis" },
    ];
    for (const change of invalid) await assert.rejects(stepNativeEpochV1({ ...options, ...change }));
    assert.equal(requests, 0);
    await assert.rejects(lstat(options.directory), { code: "ENOENT" });
  } finally { await rm(directory, { recursive: true, force: true }); }
});

import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  address,
  createSolanaRpcFromTransport,
  generateKeyPairSigner,
  type RpcTransport,
} from "@solana/kit";
import { CheckpointStore } from "../client/checkpoint.js";
import { DurableTransactions } from "../client/transactions.js";

test("simulation refusal preserves its original error and returned program logs", async () => {
  const directory = await mkdtemp(join(tmpdir(), "coremine-simulation-error-"));
  try {
    const signer = await generateKeyPairSigner();
    const transport: RpcTransport = async <TResponse>({
      payload,
    }: Parameters<RpcTransport>[0]): Promise<TResponse> => {
      const request = payload as { method: string; id: string };
      let result: unknown;
      switch (request.method) {
        case "getLatestBlockhash":
          result = {
            context: { slot: 1 },
            value: {
              blockhash: "11111111111111111111111111111112",
              lastValidBlockHeight: 100,
            },
          };
          break;
        case "getRecentPrioritizationFees":
          result = [];
          break;
        case "simulateTransaction":
          result = {
            context: { slot: 1 },
            value: {
              err: { InstructionError: [2, { Custom: 6008 }] },
              logs: ["distinctive simulation failure context"],
              unitsConsumed: 1234,
            },
          };
          break;
        default:
          throw new Error(`unexpected RPC ${request.method}`);
      }
      return { jsonrpc: "2.0", id: request.id, result } as TResponse;
    };
    const rpc = createSolanaRpcFromTransport(transport);
    const state = {
      version: 1 as const,
      binding: "diagnostic",
      completedActions: [],
    };
    const tx = new DurableTransactions(
      rpc,
      signer,
      new CheckpointStore(directory),
      state,
      0n,
    );
    await assert.rejects(
      tx.submit("late-proof", {
        programAddress: address("11111111111111111111111111111111"),
        accounts: [],
        data: new Uint8Array(),
      }),
      (error) => {
        assert.ok(error instanceof Error);
        assert.match(error.message, /6008/);
        assert.match(error.message, /distinctive simulation failure context/);
        return true;
      },
    );
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

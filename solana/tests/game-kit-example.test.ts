// Runs every documented game-integration sample (examples/game-kit-example.ts) against LiteSVM.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { generateKeyPairSigner, type Instruction, type TransactionSigner } from "@solana/kit";
import { COREMINE_DEVNET, type CoremineCoin } from "../client/game-kit.js";
import { PROGRAM, TOKEN_GATE } from "../client/admitted-deployment.js";
import { amounts, balanceOf, checkCoin, deposit, devnetReader, mine, payout } from "../examples/game-kit-example.js";
import { chain, reader, send } from "./coin-fixture.js";

test("the documented samples check the coin, convert amounts, deposit, pay out and read balances", async () => {
  const coin = COREMINE_DEVNET;
  const { svm, player, operator } = await chain(coin, { funded: 10_000_000n });
  const read = reader(svm);
  const sent = (payer: TransactionSigner, instructions: Instruction[]) =>
    send(svm, payer as never, instructions).then(() => undefined);
  assert.equal(typeof devnetReader("https://api.devnet.solana.com"), "function");
  assert.deepEqual(await checkCoin(read, coin), { decimals: 6, supply: 10_000_000n });
  assert.deepEqual(amounts(), { stake: 2_500_000n, shown: "333.333333" });
  assert.equal(await balanceOf(read, player.address, coin), 10_000_000n);
  await deposit(sent, player, operator.address, coin);
  assert.equal(await balanceOf(read, player.address, coin), 7_500_000n);
  assert.equal(await balanceOf(read, operator.address, coin), 2_500_000n);
  const winner = await generateKeyPairSigner();
  await payout(sent, operator, winner.address, coin);
  assert.equal(await balanceOf(read, winner.address, coin), 1_000_000n);
  assert.equal(await balanceOf(read, operator.address, coin), 1_500_000n);
});

test("the documented mining sample writes a config, spawns, reports and stops the worker", async () => {
  // The coin of this source tree's program IDs (devnet's on the release tag).
  const coin: CoremineCoin = { ...COREMINE_DEVNET, miningProgram: PROGRAM, gate: TOKEN_GATE };
  const directory = await mkdtemp(join(tmpdir(), "coremine-example-"));
  // No keypair file here: the worker refuses in preflight, before any request or signature.
  const output = await mine(directory, (await generateKeyPairSigner()).address, coin);
  assert.equal(output.status, "refused");
});

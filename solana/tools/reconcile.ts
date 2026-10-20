// Reconciles one currency's mining against finalized chain state, for any number of
// workers (payer, recipient and the worker's `status` document each): every transaction
// each payer signed since a slot, its fee and compute units, the rent it locked in accounts
// still open and the rent it got back, each recipient's minted rewards, the mint supply and
// the currency's mined total. Every check compares what the worker reported with the chain.
// It reads only. It prints one JSON document.
//
//   reconcile.ts --url <RPC> --currency <address> --since-slot <slot>
//     --worker <payer>,<recipient>,<status JSON file>[,<payer balance at since-slot>] ...
//     [--in-flight <signature> ...]   (sent but unjournaled; also read from each status's pendingSignatures)
import { parseArgs } from "node:util";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  address,
  getBase58Encoder,
  type Address,
  type Signature,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import { fetchMint, fetchToken, findAssociatedTokenPda } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { PROGRAM } from "../client/native-client.js";
import { createWorkerRpc } from "../client/rpc.js";

const COMPUTE_BUDGET = address("ComputeBudget111111111111111111111111111111");
const MAXIMUM_COMPUTE_UNITS = 1_400_000n;
const json = (value: unknown, space?: number) => JSON.stringify(value, (_, item: unknown) =>
  typeof item === "bigint" ? item.toString() : item, space);
type Rpc = ReturnType<typeof createWorkerRpc>;

interface WorkerInput { payer: Address; recipient: Address; status: Record<string, any>; baseline?: bigint }

/** The mining-program instruction names of a transaction, in order (other programs by address). */
function label(programs: Array<Address>, instructions: Array<{ programIdIndex: number; data: string }>) {
  const names: Array<string> = [];
  for (const instruction of instructions) {
    const program = programs[instruction.programIdIndex]!;
    if (program === COMPUTE_BUDGET) continue;
    if (program !== PROGRAM) { names.push(program.slice(0, 8)); continue; }
    const data = getBase58Encoder().encode(instruction.data);
    const match = idl.instructions.find((entry) => entry.discriminator.every((value, index) => data[index] === value));
    names.push(match?.name ?? "unknown");
  }
  return names.join("+");
}
/** The SetComputeUnitLimit a transaction requested, if any. */
function requestedUnits(programs: Array<Address>, instructions: Array<{ programIdIndex: number; data: string }>) {
  for (const instruction of instructions) {
    if (programs[instruction.programIdIndex] !== COMPUTE_BUDGET) continue;
    const data = getBase58Encoder().encode(instruction.data);
    if (data[0] === 2 && data.length === 5) return BigInt(new DataView(data.buffer, data.byteOffset).getUint32(1, true));
  }
  return undefined;
}

async function history(rpc: Rpc, payer: Address, sinceSlot: bigint) {
  const signatures: Array<Signature> = [];
  let before: Signature | undefined;
  for (;;) {
    const page = await rpc.getSignaturesForAddress(payer, { commitment: "finalized", limit: 1000,
      ...(before ? { before } : {}) }).send();
    const fresh = page.filter((item) => item.slot > sinceSlot);
    signatures.push(...fresh.map((item) => item.signature));
    if (page.length < 1000 || fresh.length < page.length) break;
    before = page.at(-1)!.signature;
  }
  const transactions = [];
  for (const signature of signatures.reverse()) {
    const transaction = await rpc.getTransaction(signature, { commitment: "finalized", encoding: "json",
      maxSupportedTransactionVersion: 0 }).send();
    if (!transaction?.meta) throw new Error(`transaction ${signature} has no finalized metadata`);
    const keys = transaction.transaction.message.accountKeys as Array<Address>;
    if (keys[0] !== payer) continue; // the payer took part but did not pay (for example a transfer to it)
    transactions.push({ signature, slot: transaction.slot, keys, meta: transaction.meta,
      instructions: transaction.transaction.message.instructions as unknown as Array<{ programIdIndex: number; data: string }> });
  }
  return transactions;
}

async function reconcile(argv: ReadonlyArray<string>) {
  const { values } = parseArgs({ args: Array.from(argv), strict: true, allowPositionals: false, options: {
    url: { type: "string" }, currency: { type: "string" }, "since-slot": { type: "string" },
    worker: { type: "string", multiple: true }, "in-flight": { type: "string", multiple: true } } });
  // Signatures a stopped worker had sent but not yet journaled (its journals' `pending`): they
  // may have landed. The chain's debit includes them; the worker's totals do not yet.
  const inFlight = new Set(values["in-flight"] ?? []);
  if (!values.url || !values.currency || !values["since-slot"] || !values.worker?.length)
    throw new Error("usage: reconcile.ts --url <RPC> --currency <address> --since-slot <slot> --worker <payer>,<recipient>,<status file>[,<baseline>] ...");
  const rpc = createWorkerRpc(values.url);
  const currencyAddress = address(values.currency);
  const sinceSlot = BigInt(values["since-slot"]);
  const workers: Array<WorkerInput> = [];
  for (const item of values.worker) {
    const [payer, recipient, file, baseline] = item.split(",");
    const status = JSON.parse(await readFile(file!, "utf8"));
    // A stopped worker's status names the transactions it sent but has not journaled.
    for (const journey of status.active ?? []) for (const signature of journey.pendingSignatures ?? []) inFlight.add(signature);
    workers.push({ payer: address(payer!), recipient: address(recipient!), status,
      ...(baseline ? { baseline: BigInt(baseline) } : {}) });
  }
  const finalized = { commitment: "finalized" as const };
  const program = new Program<Solana>(idl as Solana, { rpc });
  const currency = (await program.account.nativeCurrency.fetch(currencyAddress, finalized)).data;
  const tokenProgram = (await rpc.getAccountInfo(currency.mint, { ...finalized, encoding: "base64" }).send()).value!.owner;
  const epochCache = new Map<Address, Awaited<ReturnType<typeof program.account.nativeEpoch.fetchNullable>>>();
  const epochOf = async (key: Address) => {
    if (!epochCache.has(key)) epochCache.set(key, await program.account.nativeEpoch.fetchNullable(key, finalized));
    return epochCache.get(key)!;
  };
  const reports = [];
  let rewardsTotal = 0n;
  for (const worker of workers) {
    const transactions = await history(rpc, worker.payer, sinceSlot);
    const created = new Map<Address, { lamports: bigint; label: string }>();
    const closed = new Set<Address>();
    const byLabel = new Map<string, { count: number; failed: number; feeLamports: bigint; maxUnits: bigint;
      minUnits: bigint; totalUnits: bigint; maxRequested: bigint }>();
    let fees = 0n, succeeded = 0, failed = 0, debit = 0n, inFlightFees = 0n, inFlightLanded = 0;
    for (const transaction of transactions) {
      const { meta, keys } = transaction;
      const name = label(keys, transaction.instructions);
      const units = BigInt(meta.computeUnitsConsumed ?? 0);
      const entry = byLabel.get(name) ?? { count: 0, failed: 0, feeLamports: 0n, maxUnits: 0n, minUnits: units,
        totalUnits: 0n, maxRequested: 0n };
      entry.count += 1; entry.feeLamports += meta.fee; entry.totalUnits += units;
      if (meta.err !== null) entry.failed += 1;
      if (units > entry.maxUnits) entry.maxUnits = units;
      if (units < entry.minUnits) entry.minUnits = units;
      const requested = requestedUnits(keys, transaction.instructions) ?? 0n;
      if (requested > entry.maxRequested) entry.maxRequested = requested;
      byLabel.set(name, entry);
      fees += meta.fee;
      if (inFlight.has(transaction.signature)) { inFlightFees += meta.fee; inFlightLanded += 1; }
      else if (meta.err === null) succeeded += 1; else failed += 1;
      debit += BigInt(meta.preBalances[0]!) - BigInt(meta.postBalances[0]!);
      keys.forEach((key, index) => {
        if (index === 0) return;
        const before = BigInt(meta.preBalances[index]!), after = BigInt(meta.postBalances[index]!);
        if (before === 0n && after > 0n) { created.set(key, { lamports: after, label: name }); closed.delete(key); }
        else if (before > 0n && after === 0n && created.has(key)) closed.add(key);
      });
    }
    // Rent the payer locked: every account its transactions created that is still open.
    const open = [...created.keys()].filter((key) => !closed.has(key));
    let locked = 0n, refunded = 0n;
    const lockedBy: Record<string, { accounts: number; lamports: bigint }> = {};
    for (let index = 0; index < open.length; index += 100) {
      const batch = open.slice(index, index + 100);
      const accounts = (await rpc.getMultipleAccounts(batch, { ...finalized, encoding: "base64" }).send()).value;
      accounts.forEach((account, offset) => {
        if (!account) { closed.add(batch[offset]!); return; }
        const data = Buffer.from(account.data[0], "base64");
        const kind = account.owner === PROGRAM
          ? idl.accounts.find((entry) => entry.discriminator.every((value, at) => data[at] === value))?.name ?? "mining"
          : account.owner === tokenProgram ? "TokenAccount" : account.owner;
        locked += account.lamports;
        lockedBy[kind] = { accounts: (lockedBy[kind]?.accounts ?? 0) + 1, lamports: (lockedBy[kind]?.lamports ?? 0n) + account.lamports };
      });
    }
    for (const key of closed) refunded += created.get(key)!.lamports;
    // Rewards: each epoch this worker collected minted budget / count to its recipient.
    let expected = 0n;
    const unavailable: Array<string> = [];
    const epochs = [];
    for (const item of (worker.status.epochs ?? []) as Array<{ epoch: Address; epochNumber: string; outcome: string }>) {
      const read = await epochOf(item.epoch);
      if (!read.exists) { unavailable.push(item.epochNumber); continue; }
      epochs.push({ epochNumber: item.epochNumber, outcome: item.outcome, count: read.data.count,
        collectedCount: read.data.collectedCount });
      if (item.outcome === "collected") expected += read.data.budget / read.data.count;
    }
    const [destination] = await findAssociatedTokenPda({ owner: worker.recipient, tokenProgram, mint: currency.mint });
    const tokens = await fetchToken(rpc, destination, finalized).then((item) => item.data.amount, () => 0n);
    rewardsTotal += tokens;
    const balance = (await rpc.getBalance(worker.payer, finalized).send()).value;
    const totals = worker.status.totals ?? {};
    const checks = {
      feesMatchStatus: (fees - inFlightFees).toString() === totals.feeLamports,
      transactionsMatchStatus: succeeded === totals.transactions && failed === totals.failedTransactions,
      rewardsMatchChain: unavailable.length === 0 && tokens === expected
        && (totals.rewardTokens === undefined || totals.rewardTokens === expected.toString()),
      debitIsFeesPlusLockedRent: debit === fees + locked,
      ...(worker.baseline === undefined ? {} : { balanceIsBaselineMinusDebit: balance === worker.baseline - debit }),
      statusBalanceMatchesChain: worker.status.budget === undefined || worker.status.budget.balanceLamports === balance.toString(),
    };
    const collected = epochs.filter((item) => item.outcome === "collected").length;
    reports.push({ payer: worker.payer, recipient: worker.recipient, checks,
      chain: { transactions: succeeded, failedTransactions: failed, feeLamports: fees, debitLamports: debit,
        inFlightLanded, inFlightFeeLamports: inFlightFees,
        lockedRentLamports: locked, lockedRent: lockedBy, refundedRentLamports: refunded,
        createdAccounts: created.size, closedAccounts: closed.size, rewardTokens: tokens, expectedRewardTokens: expected,
        balanceLamports: balance },
      status: { transactions: totals.transactions, failedTransactions: totals.failedTransactions,
        feeLamports: totals.feeLamports, rewardTokens: totals.rewardTokens },
      epochs, ...(unavailable.length ? { rewardsUnavailable: unavailable } : {}),
      perCollectedEpoch: collected === 0 ? null : { feeLamports: fees / BigInt(collected),
        lockedRentLamports: locked / BigInt(collected), transactions: (succeeded + failed) / collected },
      computeUnits: Object.fromEntries([...byLabel].sort().map(([name, entry]) => [name, { ...entry,
        meanUnits: entry.totalUnits / BigInt(entry.count), maxShareOfLimit: Number(entry.maxUnits * 10000n / MAXIMUM_COMPUTE_UNITS) / 10000,
        headroomToRequested: entry.maxRequested === 0n ? null : entry.maxRequested - entry.maxUnits }])) });
  }
  const supply = (await fetchMint(rpc, currency.mint, finalized)).data.supply;
  const checks = { mintSupplyIsMinedTotal: supply === currency.minedTotal,
    mintSupplyIsRecipientsRewards: supply === rewardsTotal };
  const passed = Object.values(checks).every(Boolean) && reports.every((report) => Object.values(report.checks).every(Boolean));
  return { status: passed ? "passed" : "failed", currency: currencyAddress, mint: currency.mint, sinceSlot,
    latestEpoch: currency.latestEpoch, minedTotal: currency.minedTotal, mintSupply: supply, checks, workers: reports };
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    const result = await reconcile(process.argv.slice(2));
    process.stdout.write(`${json({ version: 1, ...result })}\n`);
    process.exitCode = result.status === "passed" ? 0 : 1;
  } catch (thrown) {
    process.stdout.write(`${json({ version: 1, status: "failed", detail: (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 500) })}\n`);
    process.exitCode = 1;
  }
}

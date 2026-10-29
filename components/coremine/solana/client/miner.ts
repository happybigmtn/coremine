import { spawn } from "node:child_process";
import type { Address } from "@solana/kit";
import { getAddressEncoder } from "@solana/kit";
import { CheckpointStore, type JourneyLease } from "./checkpoint.js";

export interface MiningStatement {
  genesis: Uint8Array;
  program: Address;
  currency: Address;
  recipient: Address;
  modulus: Uint8Array;
  squarings: bigint;
  epoch: bigint;
  seed: Uint8Array;
  paidTip?: { amount: bigint; payee: Address | null; budget: bigint };
}
export interface FinalizedBoundary {
  slot: bigint;
  hash: string;
  timestamp: bigint;
  finalizedSlot: bigint;
}
const hex = (bytes: Uint8Array) => `0x${Buffer.from(bytes).toString("hex")}`;
export class NativeMiner {
  constructor(
    readonly executable: string,
    readonly directory: string,
    readonly lease: JourneyLease,
    /** Aborting it ends the run: the miner's whole process group is terminated and waited
     * for, so nothing that inherited the journey lease outlives the run. */
    readonly signal?: AbortSignal,
  ) {}
  async run(
    statement: MiningStatement,
    boundaries?: Array<FinalizedBoundary>,
    deadline?: bigint,
  ): Promise<Map<string, Record<string, unknown>>> {
    const aborted = () => new Error("Native miner run aborted: the worker is stopping");
    if (this.signal?.aborted) throw aborted();
    await new CheckpointStore(this.directory).initialize();
    const bytes = (a: Address) => new Uint8Array(getAddressEncoder().encode(a));
    const args = [
      boundaries ? "native-prove" : "native-run",
      "--dir",
      this.directory,
      "--genesis",
      hex(statement.genesis),
      "--program",
      hex(bytes(statement.program)),
      "--currency",
      hex(bytes(statement.currency)),
      "--recipient",
      hex(bytes(statement.recipient)),
      "--modulus",
      hex(statement.modulus),
      "--squarings",
      statement.squarings.toString(),
      "--rounds",
      "64",
      "--epoch",
      statement.epoch.toString(),
      "--seed",
      hex(statement.seed),
    ];
    if (statement.paidTip) {
      args.push("--tip",statement.paidTip.amount.toString(),"--budget",statement.paidTip.budget.toString());
      if(statement.paidTip.payee!==null)args.push("--native-payee",hex(bytes(statement.paidTip.payee)));
    }
    if (boundaries) {
      if (deadline === undefined || boundaries.length < 2)
        throw new Error(
          "Two independently observed finalized boundary reports required",
        );
      args.push(
        "--commit-deadline",
        deadline.toString(),
        "--settled-tag",
        "finalized",
      );
      for (const report of boundaries)
        args.push(
          "--tag-boundary-report",
          `${report.slot}:${report.hash}:${report.timestamp}:${report.finalizedSlot}`,
        );
    }
    if (this.signal?.aborted) throw aborted();
    // An abortable run leads its own process group, so a stop reaches every process the
    // miner started, not only the first.
    const child = spawn(this.executable, args, {
      stdio: ["ignore", "pipe", "pipe", this.lease.descriptor],
      shell: false,
      detached: this.signal !== undefined,
    });
    const signalGroup = (signal: NodeJS.Signals) => {
      try { if (child.pid !== undefined) process.kill(-child.pid, signal); } catch {}
    };
    let escalation: NodeJS.Timeout | undefined;
    const stop = () => {
      signalGroup("SIGTERM");
      escalation = setTimeout(() => signalGroup("SIGKILL"), 5000);
    };
    this.signal?.addEventListener("abort", stop, { once: true });
    let output = "";
    let errors = "";
    const outputStream = child.stdout,
      errorStream = child.stderr;
    if (!outputStream || !errorStream) {
      child.kill();
      throw new Error("Native miner missing output pipes");
    }
    outputStream.setEncoding("utf8");
    errorStream.setEncoding("utf8");
    outputStream.on("data", (chunk: string) => {
      output += chunk;
    });
    errorStream.on("data", (chunk: string) => {
      errors += chunk;
    });
    let exit: number | null, signal: NodeJS.Signals | null;
    try {
      [exit, signal] = await new Promise<
        [number | null, NodeJS.Signals | null]
      >((resolve, reject) => {
        child.on("error", reject);
        child.on("close", (code, signal) => resolve([code, signal]));
      });
    } finally {
      this.signal?.removeEventListener("abort", stop);
      clearTimeout(escalation);
    }
    if (this.signal?.aborted) throw aborted();
    if (exit !== 0) {
      // A crashed miner may leave a torn last line: report the exit cause and
      // any structured refusal it managed to write, never a JSON parse error.
      const rows = new Map<string, Record<string, unknown>>();
      for (const line of output.split("\n")) {
        try {
          const row: unknown = JSON.parse(line);
          if (typeof row === "object" && row !== null && "step" in row && typeof row.step === "string")
            rows.set(row.step, row as Record<string, unknown>);
        } catch {}
      }
      const reason = rows.get("refused")?.code ?? rows.get("failed")?.what;
      const cause = signal === null ? `exit code ${String(exit)}` : `signal ${signal}`;
      throw new Error(
        reason === undefined
          ? `Native miner failed with ${cause}: ${errors.trim()}`
          : `Native miner refused or failed: ${String(reason)} (${cause})`,
      );
    }
    const records = new Map<string, Record<string, unknown>>();
    for (const line of output.trim().split("\n")) {
      const row: unknown = JSON.parse(line);
      if (
        typeof row !== "object" ||
        row === null ||
        !("step" in row) ||
        typeof row.step !== "string"
      )
        throw new Error("Invalid native miner output");
      records.set(row.step, row as Record<string, unknown>);
    }
    return records;
  }
}
export function textField(
  record: Record<string, unknown> | undefined,
  name: string,
): string {
  if (typeof record?.[name] !== "string")
    throw new Error(`Native miner missing ${name}`);
  return record[name];
}

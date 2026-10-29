import { constants } from "node:fs";
import { open, lstat, mkdir, readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { spawn } from "node:child_process";

export type JourneyLease = (() => Promise<void>) & {
  readonly descriptor: number;
};

/** Another live process (a worker, or a miner child that outlived its killed worker) holds
 * this journey's lease. It is released when that process exits. */
export class JourneyLockedError extends Error {
  constructor() {
    super("Journey already has a live worker");
    this.name = "JourneyLockedError";
  }
}

export interface PendingTransaction {
  action: string;
  signature: string;
  wireBase64: string;
  lastValidBlockHeight: string;
  /** The exact fee quoted for this budgeted message before it was signed. */
  feeLamports?: string;
  /** Compute budget selected for this exact signed transaction. */
  computeUnitLimit?: number;
}
export interface TransactionJournal {
  pending?: PendingTransaction;
  failure?: string;
  completedActions: Array<string>;
  /** Actions whose transaction landed and failed (each paid its fee), in landing order. */
  failedActions?: Array<string>;
  /** Fees of this journal's landed budgeted transactions, succeeded or failed. */
  feeLamports?: string;
  computeUnitLimits?: Record<string, number>;
  minimumContextSlot?: string;
}
export interface JourneyCheckpoint extends TransactionJournal {
  version: 1;
  binding: string;
  commitment?: string;
  proofData?: string;
  hint?: number;
  transcript?: string;
  collected?: boolean;
  paused?: boolean;
}
/** A canonical native u64 lamport amount as a decimal string. */
function lamports(value: unknown): boolean {
  return typeof value === "string" && /^(0|[1-9][0-9]*)$/.test(value) && BigInt(value) <= (1n << 64n) - 1n;
}
function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
export function decodeCheckpoint(
  text: string,
  binding: string,
): JourneyCheckpoint {
  const parsed: unknown = JSON.parse(text);
  if (
    !object(parsed) ||
    parsed.version !== 1 ||
    parsed.binding !== binding ||
    !Array.isArray(parsed.completedActions) ||
    !parsed.completedActions.every((x) => typeof x === "string")
  ) {
    throw new Error(
      "Checkpoint version or exact deployment/epoch/recipient/payer binding differs",
    );
  }
  for (const key of ["commitment", "proofData", "transcript", "failure"]) {
    if (parsed[key] !== undefined && typeof parsed[key] !== "string")
      throw new Error(`Invalid checkpoint ${key}`);
  }
  if (
    parsed.hint !== undefined &&
    (!Number.isSafeInteger(parsed.hint) ||
      Number(parsed.hint) < 0 ||
      Number(parsed.hint) > 65535)
  ) {
    throw new Error("Invalid checkpoint hint");
  }
  if (parsed.pending !== undefined) {
    const pending = parsed.pending;
    if (
      !object(pending) ||
      !["action", "signature", "wireBase64", "lastValidBlockHeight"].every(
        (k) => typeof pending[k] === "string",
      ) ||
      !/^(0|[1-9][0-9]*)$/.test(String(pending.lastValidBlockHeight)) ||
      (pending.feeLamports !== undefined && !lamports(pending.feeLamports)) ||
      (pending.computeUnitLimit !== undefined && !computeLimit(pending.computeUnitLimit))
    )
      throw new Error("Invalid pending transaction");
  }
  if (parsed.feeLamports !== undefined && !lamports(parsed.feeLamports))
    throw new Error("Invalid journal fee total");
  if (parsed.computeUnitLimits !== undefined && (!object(parsed.computeUnitLimits)
    || Object.values(parsed.computeUnitLimits).some((units) => !computeLimit(units))))
    throw new Error("Invalid journal compute limits");
  if (parsed.failedActions !== undefined && (!Array.isArray(parsed.failedActions)
    || parsed.failedActions.some((action: unknown) => typeof action !== "string")))
    throw new Error("Invalid failed actions");
  if (parsed.collected !== undefined && typeof parsed.collected !== "boolean")
    throw new Error("Invalid collected marker");
  if (parsed.paused !== undefined && typeof parsed.paused !== "boolean")
    throw new Error("Invalid paused marker");
  if (
    parsed.minimumContextSlot !== undefined &&
    (typeof parsed.minimumContextSlot !== "string" ||
      !/^(0|[1-9][0-9]*)$/.test(parsed.minimumContextSlot) ||
      BigInt(parsed.minimumContextSlot) > (1n << 64n) - 1n)
  )
    throw new Error("Invalid finalized read fence");
  return parsed as unknown as JourneyCheckpoint;
}

function computeLimit(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 1 && value <= 1_400_000;
}

/** Owner-only files, fsync-before-rename, and one live local process per journey. */
export interface CheckpointFormat<State> {
  readonly filename: string;
  decode(text: string, binding: string): State;
  initial(binding: string): State;
}
export class CheckpointFile<State extends TransactionJournal> {
  constructor(readonly directory: string, private readonly format: CheckpointFormat<State>) {
    if (!/^[a-z][a-z0-9-]*\.json$/.test(format.filename))
      throw new Error("Checkpoint filename must be a local basename");
  }
  async initialize(): Promise<void> {
    await mkdir(this.directory, { recursive: true, mode: 0o700 });
    const stat = await lstat(this.directory);
    if (
      !stat.isDirectory() ||
      stat.isSymbolicLink() ||
      stat.uid !== process.getuid?.() ||
      (stat.mode & 0o077) !== 0
    ) {
      throw new Error(
        "Checkpoint directory must be an owner-only real directory",
      );
    }
  }
  async lock(): Promise<JourneyLease> {
    await this.initialize();
    const path = join(this.directory, "worker.lock");
    const descriptor = await open(
      path,
      constants.O_CREAT | constants.O_RDWR | constants.O_NOFOLLOW,
      0o600,
    );
    const stat = await descriptor.stat();
    if (
      !stat.isFile() ||
      stat.uid !== process.getuid?.() ||
      (stat.mode & 0o077) !== 0
    ) {
      await descriptor.close();
      throw new Error("Unsafe checkpoint lock");
    }
    // flock operates on inherited descriptor 3 without a command. Its lock
    // belongs to the shared open-file description, which this parent retains.
    // Release occurs after all inherited descriptor copies close, including any
    // surviving C computation; no stale PID-file reaper is needed.
    try {
      await new Promise<void>((resolve, reject) => {
        const child = spawn("flock", ["--exclusive", "--nonblock", "3"], {
          stdio: ["ignore", "ignore", "pipe", descriptor.fd],
          shell: false,
        });
        child.once("error", reject);
        // flock --nonblock exits 1 when the lock is held; anything else is a failure.
        child.once("close", (code) =>
          code === 0
            ? resolve()
            : reject(code === 1 ? new JourneyLockedError()
              : new Error(`Journey lock flock failed with exit code ${String(code)}`)),
        );
      });
    } catch (error) {
      await descriptor.close();
      throw error;
    }
    return Object.assign(
      async () => {
        await descriptor.close();
      },
      { descriptor: descriptor.fd },
    );
  }

  async load(binding: string): Promise<State> {
    await this.initialize();
    const path = join(this.directory, this.format.filename);
    try {
      const stat = await lstat(path);
      if (
        !stat.isFile() ||
        stat.isSymbolicLink() ||
        stat.uid !== process.getuid?.() ||
        (stat.mode & 0o077) !== 0
      )
        throw new Error("Unsafe checkpoint file");
      const fd = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
      try {
        const text = await fd.readFile("utf8");
        return this.format.decode(text, binding);
      } finally {
        await fd.close();
      }
    } catch (error) {
      if (error instanceof Error && "code" in error && error.code === "ENOENT")
        return this.format.initial(binding);
      throw error;
    }
  }
  async save(state: State): Promise<void> {
    await this.initialize();
    const temporary = join(this.directory, `journey.${randomUUID()}.tmp`);
    const fd = await open(
      temporary,
      constants.O_CREAT |
        constants.O_EXCL |
        constants.O_WRONLY |
        constants.O_NOFOLLOW,
      0o600,
    );
    try {
      await fd.writeFile(JSON.stringify(state));
      await fd.sync();
    } finally {
      await fd.close();
    }
    await rename(temporary, join(this.directory, this.format.filename));
    const directory = await open(this.directory, constants.O_RDONLY);
    try {
      await directory.sync();
    } finally {
      await directory.close();
    }
  }
}

// The original mining checkpoint format and filename remain unchanged.
export class CheckpointStore extends CheckpointFile<JourneyCheckpoint> {
  constructor(directory: string) {
    super(directory, {
      filename: "journey.json",
      decode: decodeCheckpoint,
      initial: (binding) => ({ version: 1, binding, completedActions: [] }),
    });
  }
}

export type NativeJourneyKindV1 =
  | "direct"
  | "paid-tip"
  | "pda-paid-tip"
  | "aggregate";
export interface NativeJourneyControlOptionsV1 {
  directory: string;
  binding: string;
  kind: NativeJourneyKindV1;
  action: "status" | "pause" | "resume";
}
export interface NativeJourneyControlStatusV1 {
  version: 1;
  kind: NativeJourneyKindV1;
  evidence: "local-checkpoint-only";
  paused: boolean;
  hasPendingTransaction: boolean;
  pendingMayStillLand: boolean;
  hasRetainedFailure: boolean;
  locallyCollected: boolean;
  completedActionCount: number;
  minimumContextSlot: string | null;
  ready_to_mine: false;
}

/** One local control operation at a kernel-locked boundary; no worker or RPC is started. */
export async function controlNativeJourneyV1(
  options: NativeJourneyControlOptionsV1,
): Promise<NativeJourneyControlStatusV1> {
  options = Object.freeze({ ...options });
  const formats = {
    direct: { filename: "journey.json", kind: undefined },
    "paid-tip": { filename: "paid-tip-v1.json", kind: "native-paid-tip-v1" },
    "pda-paid-tip": { filename: "pda-paid-tip-v1.json", kind: "native-pda-paid-tip-v1" },
    aggregate: { filename: "aggregate-v1.json", kind: "native-aggregate-v1" },
  } as const;
  if (
    !Object.hasOwn(formats, options.kind) ||
    !["status", "pause", "resume"].includes(options.action) ||
    typeof options.directory !== "string" || options.directory.length === 0 ||
    typeof options.binding !== "string" || !/^[0-9a-f]{64}$/.test(options.binding)
  )
    throw new Error("Invalid local journey control kind, action or exact binding");
  // A status request never invents a missing journey. The existing loader checks
  // private ownership/modes and O_NOFOLLOW again while the shared lease is held.
  const format = formats[options.kind];
  const directory = await lstat(options.directory);
  if (
    !directory.isDirectory() || directory.isSymbolicLink() ||
    directory.uid !== process.getuid?.() || (directory.mode & 0o077) !== 0
  )
    throw new Error("Unsafe local journey control directory");
  await lstat(join(options.directory, format.filename));
  const store = new CheckpointFile<JourneyCheckpoint>(options.directory, {
    filename: format.filename,
    initial: () => {
      throw new Error("Existing local journey checkpoint is required");
    },
    decode: (text, binding) => {
      const decoded = decodeCheckpoint(text, binding);
      const kind: unknown = Reflect.get(decoded, "kind");
      if (kind !== format.kind) throw new Error("Local journey checkpoint kind differs");
      return decoded;
    },
  });
  const release = await store.lock();
  try {
    const state = await store.load(options.binding);
    if (options.action === "pause") {
      state.paused = true;
      await store.save(state);
    } else if (options.action === "resume") {
      delete state.paused;
      await store.save(state);
    }
    return {
      version: 1,
      kind: options.kind,
      evidence: "local-checkpoint-only",
      paused: state.paused === true,
      hasPendingTransaction: state.pending !== undefined,
      pendingMayStillLand: state.pending !== undefined,
      hasRetainedFailure: state.failure !== undefined,
      locallyCollected: state.collected === true,
      completedActionCount: state.completedActions.length,
      minimumContextSlot: state.minimumContextSlot ?? null,
      ready_to_mine: false,
    };
  } finally {
    await release();
  }
}

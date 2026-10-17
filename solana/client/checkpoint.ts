import { constants } from "node:fs";
import { open, lstat, mkdir, readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { spawn } from "node:child_process";

export type JourneyLease = (() => Promise<void>) & {
  readonly descriptor: number;
};

export interface PendingTransaction {
  action: string;
  signature: string;
  wireBase64: string;
  lastValidBlockHeight: string;
}
export interface TransactionJournal {
  pending?: PendingTransaction;
  failure?: string;
  completedActions: Array<string>;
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
      !/^(0|[1-9][0-9]*)$/.test(String(pending.lastValidBlockHeight))
    )
      throw new Error("Invalid pending transaction");
  }
  if (parsed.collected !== undefined && typeof parsed.collected !== "boolean")
    throw new Error("Invalid collected marker");
  if (
    parsed.minimumContextSlot !== undefined &&
    (typeof parsed.minimumContextSlot !== "string" ||
      !/^(0|[1-9][0-9]*)$/.test(parsed.minimumContextSlot) ||
      BigInt(parsed.minimumContextSlot) > (1n << 64n) - 1n)
  )
    throw new Error("Invalid finalized read fence");
  return parsed as unknown as JourneyCheckpoint;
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
        child.once("close", (code) =>
          code === 0
            ? resolve()
            : reject(
                new Error("Journey already has a live worker or flock failed"),
              ),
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

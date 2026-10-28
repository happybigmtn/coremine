import { readFile, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { address, assertIsSignatureBytes, getBase58Encoder, getBase58Decoder,
  getPublicKeyFromAddress, verifySignature, type Address } from "@solana/kit";
import { nextRevision, parseCadence, parseRevision, parseSignedClaimsPerDay,
  type CadenceConfig, type CadenceSource } from "./cadence.js";

export interface CadenceApi { url: string; cluster: "devnet" | "mainnet-beta"; site: string }
export interface CadenceRecordContext {
  api: CadenceApi; genesis: string; program: Address; currency: Address; recipient: Address;
  /** Public read of the signer's live NativeHelper PDA. Errors mean unavailable, not revoked. */
  helperExists?: (signer: Address) => Promise<boolean>;
}
export interface VerifiedCadenceRecord {
  revision: bigint; config: CadenceConfig; message: string; signature: string; signer: Address;
  raw: unknown;
}
export class VoidedCadenceRecord extends Error {}
const object = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const decimal = (value: unknown): bigint => {
  if (typeof value !== "string" || value.trim() !== value || !/^(0|[1-9][0-9]*)$/.test(value) || BigInt(value) > (1n << 64n) - 1n)
    throw new Error("noncanonical cadence integer");
  return BigInt(value);
};

/** Public-read protocol: crypto/cadence-api-sketch-20261027:docs/cadence-api-sketch.md §3/§7.2.
 * A saved record outlives its short write window; the signed TTL is still checked. */
export async function verifyCadenceRecord(raw: unknown, context: CadenceRecordContext,
  previous?: VerifiedCadenceRecord): Promise<VerifiedCadenceRecord> {
  if (!object(raw) || !object(raw.signed) || typeof raw.signed.message !== "string"
    || typeof raw.signed.signature !== "string" || typeof raw.signed.signer !== "string")
    throw new Error("malformed cadence record");
  const { message, signature } = raw.signed;
  if (Buffer.byteLength(message) > 2048 || !/^[\x20-\x7e\n]+$/.test(message)
    || signature.length < 64 || signature.length > 88) throw new Error("invalid cadence text or signature length");
  const lines = message.split("\n");
  const keys = ["Genesis", "Mine program", "Currency", "Site", "API", "Recipient", "Signer", "Setting version",
    "Claims per day", "Phase seconds", "Previous revision", "Nonce", "Issued at", "Valid until"];
  if (lines.length !== 19 || lines[0] !== "Rsociety Core mining: set claim schedule (cadence-v1)"
    || lines[1] !== "" || lines[2] !== "Set how often this miner claims. This does not move any funds."
    || lines[3] !== "" || lines[4] !== (context.api.cluster === "devnet"
      ? "Network: Solana devnet (chain=devnet)" : "Network: Solana mainnet (chain=mainnet-beta)"))
    throw new Error("cadence domain or template differs");
  const values = keys.map((key, i) => {
    const prefix = `${key}: `, line = lines[i + 5]!;
    if (!line.startsWith(prefix) || line.length === prefix.length) throw new Error(`invalid cadence ${key}`);
    return line.slice(prefix.length);
  });
  const [genesis, program, currency, site, api, recipient, signerText, version, claimsPerDay, phaseSeconds,
    prev, nonce, issued, valid] = values;
  if (genesis !== context.genesis || program !== context.program || currency !== context.currency
    || site !== context.api.site || api !== context.api.url || recipient !== context.recipient
    || signerText !== raw.signed.signer || version !== "1"
    || raw.recipient !== recipient || raw.genesis !== genesis || raw.cluster !== context.api.cluster)
    throw new Error("cadence record is for another deployment, recipient or origin");
  address(genesis!); address(program!); address(currency!); address(recipient!);
  const signer = address(signerText!);
  const config = parseCadence({ claimsPerDay: parseSignedClaimsPerDay(claimsPerDay!), phaseSeconds });
  if (typeof raw.revision !== "string") throw new Error("noncanonical cadence revision");
  const previousRevision = parseRevision(prev!), revision = parseRevision(raw.revision);
  if (revision !== nextRevision(previousRevision) || !/^[0-9a-f]{32}$/.test(nonce!)
    || decimal(valid) <= decimal(issued) || decimal(valid) - decimal(issued) > 300n)
    throw new Error("invalid cadence revision, nonce or write TTL");
  if (previous && (revision < previous.revision || (revision === previous.revision
    && (message !== previous.message || signature !== previous.signature || signer !== previous.signer))))
    throw new Error("cadence revision rollback or equivocation");
  const bytes = getBase58Encoder().encode(signature);
  assertIsSignatureBytes(bytes);
  if (getBase58Decoder().decode(bytes) !== signature) throw new Error("noncanonical cadence signature");
  // Ed25519 scalar encoding must be canonical even on hosts with permissive verifiers.
  let scalar = 0n;
  for (let i = 63; i >= 32; i--) scalar = scalar * 256n + BigInt(bytes[i]!);
  if (scalar >= (1n << 252n) + 27742317777372353535851937790883648493n
    || !await verifySignature(await getPublicKeyFromAddress(signer), bytes, new TextEncoder().encode(message)))
    throw new Error("invalid cadence signature");
  if (signer !== context.recipient) {
    if (!context.helperExists) throw new Error("cadence signer is not authorized");
    if (!await context.helperExists(signer)) throw new VoidedCadenceRecord("cadence signer helper is revoked");
  }
  return { revision, config, message, signature, signer, raw };
}

export type { CadenceSource } from "./cadence.js";
export class CadenceRecordReader {
  private verified?: VerifiedCadenceRecord;
  private checkedAt = -Infinity;
  private outage = false;
  private initialized = false;
  private source: CadenceSource = "none";
  constructor(private readonly context: CadenceRecordContext, private readonly stateRoot: string,
    private readonly fetcher: typeof fetch = fetch,
    private readonly log: (reason: string) => void = (reason) => process.stderr.write(`${JSON.stringify({ cadence_fallback: { reason } })}\n`),
    private readonly persist = true) {}
  get record() { return this.verified; }
  async read(nowMs = Date.now()): Promise<{ config: CadenceConfig; source: CadenceSource; revision: string | null }> {
    const file = join(this.stateRoot, "cadence-record-v1.json");
    if (!this.initialized) {
      this.initialized = true;
      try { this.verified = await verifyCadenceRecord(JSON.parse(await readFile(file, "utf8")), this.context); }
      catch (error) {
        if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) this.log("cached record failed verification");
      }
    }
    if (nowMs - this.checkedAt >= 60_000) {
      this.checkedAt = nowMs;
      try {
        const url = new URL(`${this.context.api.url}/${this.context.recipient}`);
        url.searchParams.set("cluster", this.context.api.cluster);
        const response = await this.fetcher(url, { method: "GET", signal: AbortSignal.timeout(10_000) });
        if (response.status === 404) {
          this.verified = undefined;
          this.source = "none";
        } else {
          if (!response.ok) throw new Error(`cadence server ${response.status}`);
          const text = await response.text();
          if (Buffer.byteLength(text) > 16_384) throw new Error("cadence record is too large");
          const next = await verifyCadenceRecord(JSON.parse(text), this.context, this.verified);
          if (this.persist && (!this.verified || next.revision !== this.verified.revision)) {
            const temporary = `${file}.${randomUUID()}.tmp`;
            await writeFile(temporary, text, { mode: 0o600, flag: "wx" });
            await rename(temporary, file);
          }
          this.verified = next;
          this.source = "server";
        }
        this.outage = false;
      } catch (error) {
        if (error instanceof VoidedCadenceRecord) {
          this.verified = undefined;
          this.source = "none";
        } else {
          this.source = this.verified ? "server-cached" : "none";
          if (!this.outage) this.log(error instanceof Error ? error.message : "cadence server unavailable");
        }
        this.outage = true;
      }
    }
    return { config: this.verified?.config ?? parseCadence(), source: this.source,
      revision: this.verified ? String(this.verified.revision) : null };
  }
}

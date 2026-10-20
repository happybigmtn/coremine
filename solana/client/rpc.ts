// The worker's JSON-RPC client. Public endpoints answer a burst of requests with HTTP 429
// (rate limited) and, behind gateways, briefly with 502, 503 or 504. Such an answer means the
// endpoint is busy, not that the chain disagrees, so the request is sent again after the
// endpoint's Retry-After (or an exponential backoff) a bounded number of times. Resending is
// safe for every call the worker makes: reads are idempotent, and a resent transaction has
// the same signature, so it lands at most once.
import {
  createDefaultRpcTransport,
  createSolanaRpcFromTransport,
  isSolanaError,
  SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR,
  type RpcTransport,
} from "@solana/kit";

const BUSY = new Set([429, 502, 503, 504]);
export interface RpcRetryPolicyV1 {
  attempts: number;
  /** The first backoff when the endpoint gives no Retry-After; it doubles on each attempt. */
  firstDelayMs: number;
  /** The longest backoff, and the longest Retry-After honoured. */
  maximumDelayMs: number;
}
/** Six attempts: without Retry-After the five waits back off 0.5, 1, 2, 4 and 8 s (15.5 s in all),
 * longer than a public endpoint's 10 s rate window. A Retry-After is honoured up to 20 s, so one
 * request waits at most about 100 s in all; a proof step must not stall longer than that. */
export const DEFAULT_RPC_RETRY: RpcRetryPolicyV1 = { attempts: 6, firstDelayMs: 500, maximumDelayMs: 20_000 };

/** The delay before attempt `attempt + 1`: the endpoint's Retry-After when it gives one. */
function delay(policy: RpcRetryPolicyV1, attempt: number, retryAfter: string | null | undefined) {
  const seconds = retryAfter !== null && retryAfter !== undefined && /^[0-9]+$/.test(retryAfter.trim())
    ? Number(retryAfter.trim()) : undefined;
  const backoff = seconds === undefined ? policy.firstDelayMs * 2 ** (attempt - 1) : seconds * 1000;
  return Math.min(policy.maximumDelayMs, backoff) + Math.floor(Math.random() * 250);
}

/** Called before each resend: the HTTP status, the attempt that was refused and the delay. */
export type RpcRetryObserver = (retry: { status: number; attempt: number; delayMs: number }) => void;

export function retryingTransport(transport: RpcTransport, policy: RpcRetryPolicyV1 = DEFAULT_RPC_RETRY,
  observe?: RpcRetryObserver): RpcTransport {
  return (async (config: Parameters<RpcTransport>[0]) => {
    for (let attempt = 1; ; attempt++) {
      try { return await transport(config); }
      catch (thrown) {
        if (!isSolanaError(thrown, SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR) || !BUSY.has(thrown.context.statusCode)
          || attempt >= policy.attempts) throw thrown;
        const headers = thrown.context.headers as { get?: (name: string) => string | null } | undefined;
        const delayMs = delay(policy, attempt, headers?.get?.("retry-after"));
        observe?.({ status: thrown.context.statusCode, attempt, delayMs });
        await new Promise((done) => setTimeout(done, delayMs));
      }
    }
  }) as RpcTransport;
}

/** createSolanaRpc, with busy answers retried and each retry reported as a JSON line on stderr. */
export function createWorkerRpc(url: string, policy: RpcRetryPolicyV1 = DEFAULT_RPC_RETRY) {
  const host = new URL(url).host;
  return createSolanaRpcFromTransport(retryingTransport(createDefaultRpcTransport({ url }), policy,
    (retry) => process.stderr.write(`${JSON.stringify({ rpcRetry: { endpoint: host, ...retry } })}\n`)));
}

// The worker's JSON-RPC client. Public endpoints answer a burst of requests with HTTP 429
// (rate limited) and, behind gateways, briefly with 502, 503 or 504. Such an answer means the
// endpoint is busy, not that the chain disagrees, so the request is sent again after the
// endpoint's Retry-After (or an exponential backoff): the tools a bounded number of times, the
// mining worker for as long as the endpoint stays busy (until a stop). This transport is the
// only layer that retries busy answers. Resending is safe for every call the worker makes:
// reads are idempotent, and a resent transaction has the same signature, so it lands at most once.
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
/** The tools' policy. Six attempts: without Retry-After the five waits back off 0.5, 1, 2, 4 and
 * 8 s (15.5 s in all), longer than a public endpoint's 10 s rate window. A Retry-After is honoured
 * up to 20 s, so one request waits at most about 100 s in all. */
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

/** The one layer that retries busy answers: callers above it (the worker's step retries) see a
 * busy endpoint only once the policy's attempts are spent, and never with `attempts: Infinity`.
 * `signal` (a stop) ends a wait at once. */
export function retryingTransport(transport: RpcTransport, policy: RpcRetryPolicyV1 = DEFAULT_RPC_RETRY,
  observe?: RpcRetryObserver, signal?: AbortSignal): RpcTransport {
  return (async (config: Parameters<RpcTransport>[0]) => {
    for (let attempt = 1; ; attempt++) {
      try { return await transport(config); }
      catch (thrown) {
        if (!isSolanaError(thrown, SOLANA_ERROR__RPC__TRANSPORT_HTTP_ERROR) || !BUSY.has(thrown.context.statusCode)
          || attempt >= policy.attempts) throw thrown;
        const headers = thrown.context.headers as { get?: (name: string) => string | null } | undefined;
        const delayMs = delay(policy, attempt, headers?.get?.("retry-after"));
        observe?.({ status: thrown.context.statusCode, attempt, delayMs });
        await new Promise<void>((done, stop) => {
          if (signal?.aborted) { stop(signal.reason); return; }
          const timer = setTimeout(() => { signal?.removeEventListener("abort", aborted); done(); }, delayMs);
          const aborted = () => { clearTimeout(timer); stop(signal!.reason); };
          signal?.addEventListener("abort", aborted, { once: true });
        });
      }
    }
  }) as RpcTransport;
}

/** The mining worker's policy: a busy endpoint is waited out for as long as it stays busy (until
 * a stop), so the worker's own step retries never repeat a busy request. */
export const WORKER_RPC_RETRY: RpcRetryPolicyV1 = { attempts: Infinity, firstDelayMs: 500, maximumDelayMs: 20_000 };

/** createSolanaRpc, with busy answers retried and each retry reported as a JSON line on stderr. */
export function createWorkerRpc(url: string, policy: RpcRetryPolicyV1 = DEFAULT_RPC_RETRY, signal?: AbortSignal) {
  const host = new URL(url).host;
  return createSolanaRpcFromTransport(retryingTransport(createDefaultRpcTransport({ url }), policy,
    (retry) => process.stderr.write(`${JSON.stringify({ rpcRetry: { endpoint: host, ...retry } })}\n`), signal));
}

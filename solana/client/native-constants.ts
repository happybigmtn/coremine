// The shape of a native proof journey, derived from the mining program's IDL constants (the
// verifier owns its payload size, step count and per-step compute envelope), so the client's
// counts cannot drift from the program's.
import idl from "../idl/coremine.json" with { type: "json" };

const constant = (name: string): number => {
  const value = idl.constants?.find((entry) => entry.name === name)?.value;
  if (value === undefined || !/^[1-9][0-9]*$/.test(value) || !Number.isSafeInteger(Number(value)))
    throw new Error(`The IDL has no positive ${name} constant`);
  return Number(value);
};
/** The full native proof payload, in bytes. */
export const NATIVE_PROOF_BYTES = constant("NATIVE_PROOF_BYTES");
/** The verifier steps of one proof (one transaction each). */
export const NATIVE_PROOF_STEPS = constant("NATIVE_PROOF_STEPS");
/** The compute envelope of one proof-step transaction, its epoch prefix included. */
export const NATIVE_PROOF_STEP_COMPUTE_UNITS = constant("NATIVE_PROOF_STEP_COMPUTE_UNITS");
/** The client uploads the proof payload in writes of this many bytes. */
export const NATIVE_PROOF_UPLOAD_BYTES = 256;
/** The proof phase's transactions: begin, the uploads, every verifier step and admission. */
export const PROOF_INCLUSIONS = 1 + Math.ceil(NATIVE_PROOF_BYTES / NATIVE_PROOF_UPLOAD_BYTES) + NATIVE_PROOF_STEPS + 1;
/** One measured direct epoch journey: start, seed, commitment, the proof phase, collection and
 * the rent cleanup, counted as the three separate closes a real validator fell back to when it
 * refused the atomic cleanup in simulation (one transaction when it does not). */
export const EPOCH_TRANSACTIONS = 1 + 1 + 1 + PROOF_INCLUSIONS + 1 + 3;

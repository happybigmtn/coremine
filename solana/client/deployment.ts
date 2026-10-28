import { createHash } from "node:crypto";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import {
  address,
  createSolanaRpcFromTransport,
  getAddressEncoder,
  getBase58Encoder,
  getProgramDerivedAddress,
  type Instruction,
} from "@solana/kit";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { PROGRAM, TOKEN_GATE, nativeDeploymentCurrencyHashV1 } from "./native-client.js";
import { deriveNativeMintV2 } from "./mint-v2.js";
import { deriveNativeAirdropV3 } from "./airdrop-v3.js";
import { PROOF_INCLUSIONS as PROOF_INCLUSIONS_FROM_IDL } from "./native-constants.js";

const U64_MAX = (1n << 64n) - 1n;
const TIME_MAX = (1n << 63n) - 1n;
const SYSTEM = address("11111111111111111111111111111111");
const TOKEN = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const TOKEN_EXTENSIONS = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const PROOF_INCLUSIONS = BigInt(PROOF_INCLUSIONS_FROM_IDL);
const FINALIZED_DEPENDENCIES = PROOF_INCLUSIONS - 1n;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function record(value: unknown): Record<string, unknown> {
  if (!isRecord(value)) throw new Error("Expected a configuration object");
  return value;
}
function fields(
  value: Record<string, unknown>,
  allowed: ReadonlyArray<string>,
) {
  for (const key of Object.keys(value))
    if (!allowed.includes(key))
      throw new Error(`Unsupported profile field: ${key}`);
}
function text(value: unknown, field: string): string {
  if (typeof value !== "string" || value.length === 0)
    throw new Error(`${field} must be a nonempty string`);
  return value;
}
function uint(value: unknown, field: string, max = U64_MAX): bigint {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]*)$/.test(value))
    throw new Error(`${field} requires a canonical unsigned decimal string`);
  const result = BigInt(value);
  if (result > max)
    throw new Error(`${field} exceeds its supported integer domain`);
  return result;
}
function positive(value: unknown, field: string, max = U64_MAX): bigint {
  const result = uint(value, field, max);
  if (result === 0n) throw new Error(`${field} must be positive`);
  return result;
}
function fixedHex(value: unknown, size: number, field: string): Array<number> {
  if (
    typeof value !== "string" ||
    !new RegExp(`^0x[0-9a-f]{${size * 2}}$`).test(value)
  )
    throw new Error(`${field} requires exactly ${size} lowercase hex bytes`);
  return Array.from(Buffer.from(value.slice(2), "hex"));
}
function paddedText(
  value: unknown,
  size: number,
  field: string,
): Array<number> {
  const source = text(value, field);
  const bytes = Buffer.from(source, "utf8");
  if (source.includes("\0") || bytes.length > size)
    throw new Error(`${field} exceeds ${size} UTF-8 bytes or contains NUL`);
  return Array.from(Buffer.concat([bytes, Buffer.alloc(size - bytes.length)]));
}

// These are declared conservative engineering budgets, never chain measurements.
// No profile can promote itself to live qualification by changing these numbers.
function windowBudget(value: unknown) {
  const config = record(value);
  fields(config, [
    "sequentialWorkSeconds",
    "seedFinalitySeconds",
    "commitInclusionSeconds",
    "boundaryFinalitySeconds",
    "proofGenerationSeconds",
    "finalizedStepSeconds",
    "retrySeconds",
    "admissionInclusionSeconds",
  ]);
  const sequentialWorkSeconds = positive(
    config.sequentialWorkSeconds,
    "sequentialWorkSeconds",
  );
  const seedFinalitySeconds = positive(
    config.seedFinalitySeconds,
    "seedFinalitySeconds",
  );
  const commitInclusionSeconds = positive(
    config.commitInclusionSeconds,
    "commitInclusionSeconds",
  );
  const boundaryFinalitySeconds = positive(
    config.boundaryFinalitySeconds,
    "boundaryFinalitySeconds",
  );
  const proofGenerationSeconds = positive(
    config.proofGenerationSeconds,
    "proofGenerationSeconds",
  );
  const finalizedStepSeconds = positive(
    config.finalizedStepSeconds,
    "finalizedStepSeconds",
  );
  const retrySeconds = uint(config.retrySeconds, "retrySeconds");
  const admissionInclusionSeconds = positive(
    config.admissionInclusionSeconds,
    "admissionInclusionSeconds",
  );
  return {
    workSeconds:
      sequentialWorkSeconds + seedFinalitySeconds + commitInclusionSeconds,
    proofSeconds:
      boundaryFinalitySeconds +
      proofGenerationSeconds +
      FINALIZED_DEPENDENCIES * finalizedStepSeconds +
      retrySeconds +
      admissionInclusionSeconds,
    finalizedStepSeconds,
  };
}

export async function prepareNativeDeployment(input: unknown) {
  const config = record(input);
  fields(config, [
    "format",
    "label",
    "mode",
    "founder",
    "tokenProgram",
    "genesis",
    "identity",
    "name",
    "symbol",
    "modulus",
    "decimals",
    "epochBudget",
    "eraLength",
    "squarings",
    "workWindow",
    "proofWindow",
    "earliestStart",
    "latestDeploymentTimestamp",
    "airdropCeiling",
    "airdropRoot",
    "windowBudget",
  ]);
  if (config.format !== "coremine-solana-independent-profile-v1")
    throw new Error("Unsupported native deployment profile format");
  if (config.mode !== "independent-native")
    throw new Error(
      "This artifact supports independent native supply; shared currency is separate",
    );
  const label = text(config.label, "label");
  const founder = address(text(config.founder, "founder"));
  if (founder === SYSTEM) throw new Error("A nonzero founder public key is required");
  const tokenProgram = address(text(config.tokenProgram, "tokenProgram"));
  if (tokenProgram !== TOKEN && tokenProgram !== TOKEN_EXTENSIONS)
    throw new Error("Unsupported token program");
  const genesis = Array.from(
    getBase58Encoder().encode(text(config.genesis, "genesis")),
  );
  if (genesis.length !== 32)
    throw new Error("genesis must encode exactly 32 bytes");
  const identity = fixedHex(config.identity, 32, "identity");
  const modulus = fixedHex(config.modulus, 256, "modulus");
  if ((modulus[0] & 128) === 0 || (modulus[255] & 1) !== 1)
    throw new Error("modulus must be an odd full-width RSA2048 operand");
  const decimals = Number(uint(config.decimals, "decimals", 19n));
  const epochBudget = positive(config.epochBudget, "epochBudget");
  const eraLength = positive(config.eraLength, "eraLength");
  const squarings = positive(config.squarings, "squarings", TIME_MAX);
  const workWindow = positive(config.workWindow, "workWindow", TIME_MAX);
  const proofWindow = positive(config.proofWindow, "proofWindow", TIME_MAX);
  const earliestStart = uint(config.earliestStart, "earliestStart", TIME_MAX);
  const latestDeploymentTimestamp = uint(
    config.latestDeploymentTimestamp,
    "latestDeploymentTimestamp",
    TIME_MAX,
  );
  const firstStart =
    earliestStart > latestDeploymentTimestamp
      ? earliestStart
      : latestDeploymentTimestamp;
  if (firstStart + workWindow + proofWindow > TIME_MAX)
    throw new Error(
      "First possible deadline exceeds the native timestamp domain",
    );
  const airdropCeiling = uint(config.airdropCeiling, "airdropCeiling");
  const airdropRoot = fixedHex(config.airdropRoot, 32, "airdropRoot");
  // A zero root reserves supply that no Merkle proof can ever claim.
  if (airdropCeiling > 0n && airdropRoot.every((byte) => byte === 0))
    throw new Error("A positive airdropCeiling requires a nonzero airdropRoot");
  let budgetSum = 0n;
  for (let era = 0n; era < 76n; era++) budgetSum += epochBudget >> era;
  const minedLifetime = budgetSum * eraLength;
  if (minedLifetime + airdropCeiling > U64_MAX)
    throw new Error("Combined mining and reserved airdrop supply exceeds u64");
  const budget = windowBudget(config.windowBudget);
  if (workWindow <= budget.workSeconds || proofWindow <= budget.proofSeconds)
    throw new Error(
      `Windows must exceed declared design budgets for strict admission deadlines: work ${budget.workSeconds}s, proof ${budget.proofSeconds}s including ${FINALIZED_DEPENDENCIES} finalized dependencies`,
    );
  const [currency, currencyBump] = await getProgramDerivedAddress({
    programAddress: PROGRAM,
    seeds: [
      new TextEncoder().encode("native-currency"),
      getAddressEncoder().encode(founder),
      new Uint8Array(identity),
    ],
  });
  const mint = await deriveNativeMintV2(currency, new Uint8Array(genesis), TOKEN_GATE);
  const airdrop = await deriveNativeAirdropV3(currency, TOKEN_GATE);
  const supply = (
    await getProgramDerivedAddress({
      programAddress: TOKEN_GATE,
      seeds: [
        new TextEncoder().encode("native-supply"),
        getAddressEncoder().encode(currency),
      ],
    })
  )[0];
  // Passing a provider explicitly avoids Anchor's filesystem wallet default.
  // This builder has no transport capability or signer, even if called by mistake.
  const rpc = createSolanaRpcFromTransport(async () => {
    throw new Error("Deployment preparation is offline");
  });
  const program = new Program<Solana>(idl, { rpc });
  const parameters = {
    identity,
    genesis,
    name: paddedText(config.name, 64, "name"),
    symbol: paddedText(config.symbol, 16, "symbol"),
    modulus,
    decimals,
    epochBudget,
    eraLength,
    squarings,
    workWindow,
    proofWindow,
    earliestStart,
    airdropCeiling,
  };
  // The state create_currency_v3 stores, in IDL order, so admission can pin it before deployment.
  const created: IdlAccounts<Solana>["nativeCurrency"] = {
    founder, identity, genesis, mint, supply,
    name: parameters.name, symbol: parameters.symbol, modulus,
    epochBudget, eraLength, squarings, workWindow, proofWindow, earliestStart, airdropCeiling,
    minedLifetime, minedTotal: 0n, latestEpoch: 0n, seededCount: 0n, lastSeededEpoch: 0n,
    bump: currencyBump, decimals, padding: new Array<number>(6).fill(0),
  };
  const instruction: Instruction = program.instruction.createCurrencyV3(
    parameters,
    airdropRoot,
    {
      accounts: {
        payer: founder,
        currency,
        mint,
        supply,
        airdrop,
        tokenGateProgram: TOKEN_GATE,
        tokenProgram,
        systemProgram: SYSTEM,
        miningProgram: PROGRAM,
      },
    },
  );
  const artifact = {
    format: "coremine-solana-unsigned-deployment-v1",
    label,
    mode: "independent-native",
    program: PROGRAM,
    tokenGateProgram: TOKEN_GATE,
    founder,
    mint,
    currency,
    supply,
    airdrop,
    tokenProgram,
    airdropRoot: `0x${Buffer.from(airdropRoot).toString("hex")}`,
    units: {
      decimals,
      minedLifetime: minedLifetime.toString(),
      airdropCeiling: airdropCeiling.toString(),
      combinedCeiling: (minedLifetime + airdropCeiling).toString(),
    },
    windows: {
      workSeconds: workWindow.toString(),
      proofSeconds: proofWindow.toString(),
      declaredWorkBudgetSeconds: budget.workSeconds.toString(),
      declaredProofBudgetSeconds: budget.proofSeconds.toString(),
      proofInclusions: Number(PROOF_INCLUSIONS),
      interveningFinalizedDependencies: Number(FINALIZED_DEPENDENCIES),
      declaredFinalizedStepSeconds: budget.finalizedStepSeconds.toString(),
      latestDeploymentTimestamp: latestDeploymentTimestamp.toString(),
      // The profile's; create_currency stores max(this, its own clock), see createdCurrencyAdmissionV1.
      earliestStart: earliestStart.toString(),
      finalityPolicy: "finalized-with-durable-same-bank-read-fences",
      liveQualification: "UNQUALIFIED",
      collectionExpiry: null,
    },
    // Executable pins are deliberately absent: they come from separately trusted artifacts.
    admission: {
      version: 1 as const,
      genesis: text(config.genesis, "genesis"),
      currency,
      mint,
      tokenProgram,
      decimals,
      immutableCurrencySha256: nativeDeploymentCurrencyHashV1(created),
    },
    instruction: {
      programAddress: instruction.programAddress,
      accounts: instruction.accounts,
      dataBase64: Buffer.from(instruction.data ?? []).toString("base64"),
    },
    remainingAdmission: [
      "actual chain genesis and deployment Clock",
      "production modulus ceremony and work-length qualification",
      "owned program/mint identities and exact ELF/loader admission",
      "program immutability/code-version admission",
      "live work/proof scheduling and finality qualification",
      "required independent reviews and separate public-operation authority",
    ],
  };
  return {
    ...artifact,
    sha256: createHash("sha256").update(JSON.stringify(artifact)).digest("hex"),
  };
}

/** The deployment pin of a created currency. create_currency stores earliest_start as
 * max(the profile's, its own clock) (review finding G-1), so a currency created after its
 * profile's earliest start differs from the prepared prediction in that one field. Every other
 * field must be exactly as prepared, and the stored start may only be later than the profile's;
 * the pin is then the created currency's own. */
export function createdCurrencyAdmissionV1(prepared: { admission: { immutableCurrencySha256: string };
  windows: { earliestStart?: string } }, created: IdlAccounts<Solana>["nativeCurrency"]): string {
  const pinned = prepared.admission.immutableCurrencySha256;
  const actual = nativeDeploymentCurrencyHashV1(created);
  if (actual === pinned) return pinned;
  const profileStart = prepared.windows.earliestStart;
  if (profileStart === undefined || created.earliestStart <= BigInt(profileStart)
    || nativeDeploymentCurrencyHashV1({ ...created, earliestStart: BigInt(profileStart) }) !== pinned)
    throw new Error("the created currency is not the prepared currency");
  return actual;
}

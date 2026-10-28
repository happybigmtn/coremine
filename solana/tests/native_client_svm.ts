// The Rust integration test owns the SVM and synthetic signer. This IPC adapter
// transports Kit JSON-RPC payloads to actual transaction execution, without a server.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createInterface } from "node:readline";
import { readFile, writeFile, lstat, mkdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import {
  address,
  signBytes,
  createSolanaRpcFromTransport,
  createKeyPairSignerFromBytes,
  getProgramDerivedAddress,
  getAddressEncoder,
  getU64Encoder,
  getBase64EncodedWireTransaction,
  getBase64Encoder,
  getBase58Decoder,
  getTransactionDecoder,
  getCompiledTransactionMessageDecoder,
  getSignatureFromTransaction,
  createTransactionMessage,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  appendTransactionMessageInstructions,
  addSignersToTransactionMessage,
  signTransactionMessageWithSigners,
  type RpcTransport,
  type SignableMessage,
  type Address,
  type Instruction,
  type KeyPairSigner,
} from "@solana/kit";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import { fetchMint, fetchToken } from "@solana-program/token";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { buildNativePdaRootTipConsentCpiV1, type NativePdaRootTipAccountsV1 } from "../client/pda-root-tip-v1.js";
import { deriveNativeRootV1 } from "../client/root-v1.js";
import { prepareNativeAggregateV1, type NativeAggregatePlanV1 } from "../client/aggregate-v1.js";
import { nativeTipAuthorizationHashV1, deriveNativeTipV1 } from "../client/tip-v1.js";
import { deriveNativePdaWorkConsentV1, buildNativePdaWorkConsentCpiV1 } from "../client/pda-prework-v1.js";
import { buildNativePdaTipConsentCpiV1, type NativePdaTipAccountsV1 } from "../client/pda-tip-v1.js";
import { deriveNativeMintV2 } from "../client/mint-v2.js";
import { createdCurrencyAdmissionV1, prepareNativeDeployment } from "../client/deployment.js";
import { advanceModeFromEnv, leBigInt, planAdvance, PRIME_RANGE } from "../client/advance-planner.js";
import { fetchSysvarClock } from "@solana/sysvars";
import exampleProfile from "../configs/example-local-profile.json" with { type: "json" };
import {
  NativeMiningClient,
  stepNativeEpochV1,
  stepNativeMiningV1,
  admitNativeDeploymentV1,
  nativeDeploymentCurrencyHashV1,
  type NativeDeploymentAdmissionV1,
  type NativeExecutablePinV1,
  type NativeClientOptions,
  PROGRAM,
  TOKEN_GATE,
} from "../client/native-client.js";

const pending = new Map<string, (value: unknown) => void>();
let staleReadFence: bigint | undefined;
let staleReadAddress: Address | undefined;
let epochHistoryFault: string | undefined;
let miningBudgetUnavailableMethod: string | undefined;
let broadcasts = 0;
let refusedCleanupSimulation: unknown;
let cleanupFallbackConsumed = false;
let nextId = 1;
const input = createInterface({ input: process.stdin });
input.on("line", (line) => {
  const response: unknown = JSON.parse(line);
  if (typeof response === "object" && response !== null && "id" in response)
    pending.get(String(response.id))?.(response);
});
async function request(
  method: string,
  params: Array<unknown> = [],
): Promise<unknown> {
  const id = String(nextId++);
  const response = await new Promise<unknown>((resolve) => {
    pending.set(id, resolve);
    process.stdout.write(
      JSON.stringify({ jsonrpc: "2.0", id, method, params }, (_, v: unknown) =>
        typeof v === "bigint" ? Number(v) : v,
      ) + "\n",
    );
  });
  pending.delete(id);
  if (
    typeof response !== "object" ||
    response === null ||
    !("result" in response)
  ) {
    if (phase.startsWith("uncertain-") && method === "sendTransaction")
      process.kill(process.pid, "SIGKILL");
    if ((epochBootstrapMode || admissionMode) && typeof response === "object" && response !== null && "error" in response)
      return response;
    throw new Error("IPC test RPC error");
  }
  return response.result;
}
const transport: RpcTransport = async <TResponse>({
  payload,
}: Parameters<RpcTransport>[0]): Promise<TResponse> => {
  const p = payload as { method: string; params: Array<unknown>; id: string };
  if (p.method === miningBudgetUnavailableMethod)
    throw new Error("Controlled mining budget observation unavailable");
  if (p.method === "sendTransaction") broadcasts += 1;
  if (p.method === "sendTransaction" && phase === "uncertain-cleanup") {
    const journal=JSON.parse(await readFile(join(directory,...(coldMode?["cold-entry","mining"]:["journey"]),checkpointFilename),"utf8"));
    assert.equal(journal.pending.action,cleanupMode==="fallback"?"close-progress":"close-direct-v1");
    if(cleanupMode==="fallback")assert.equal(cleanupFallbackConsumed,true);
  }
  if (p.method === "simulateTransaction" && refusedCleanupSimulation !== undefined) {
    // Reuse a real failed owned-bank cleanup result to distinguish the public
    // client's unsigned-refusal fallback. This is not a program success claim.
    const result = { context: { slot: await rpc.getSlot({commitment:"finalized"}).send() }, value: refusedCleanupSimulation };
    refusedCleanupSimulation = undefined;
    cleanupFallbackConsumed = true;
    return { jsonrpc: "2.0", id: p.id, result } as TResponse;
  }
  // A lagging pool member refuses the next fenced account read (single or batched).
  const reads = p.method === "getAccountInfo" ? [p.params[0]]
    : p.method === "getMultipleAccounts" ? p.params[0] as Array<unknown> : undefined;
  if (reads && staleReadFence !== undefined
    && (staleReadAddress === undefined || reads.includes(staleReadAddress))) {
    const config = p.params[1] as { minContextSlot?: bigint };
    assert.ok(
      BigInt(config.minContextSlot ?? 0) >= staleReadFence,
      "restarted worker must fence lagging pool account reads",
    );
    staleReadFence = undefined; staleReadAddress = undefined;
    return {
      jsonrpc: "2.0",
      id: p.id,
      error: {
        code: -32016,
        message:
          "Minimum context slot has not been reached: controlled lagging pool member",
      },
    } as TResponse;
  }
  if (epochBootstrapMode && p.method === "getBlock")
    return { jsonrpc: "2.0", id: p.id, result: null } as TResponse;
  let result = await request(p.method, p.params);
  if (epochBootstrapMode && epochHistoryFault && p.method === "getAccountInfo"
    && p.params[0] === "SysvarS1otHashes111111111111111111111111111") {
    // Deliberately bad RPC observations, not fabricated onchain program state.
    const response = structuredClone(result) as {context:{slot:number};value:null|{
      owner:string;executable:boolean;space:number;data:[string,string]}};
    assert.ok(response.value);
    switch(epochHistoryFault) {
      case "null":response.value=null;break;
      case "owner":response.value.owner="11111111111111111111111111111111";break;
      case "executable":response.value.executable=true;break;
      case "space":response.value.space+=1;break;
      case "context":response.context.slot-=1;break;
      case "encoding":response.value.data[1]="base58";break;
      case "count": {
        const data=Buffer.alloc(8);data.writeBigUInt64LE(513n);response.value.data=[data.toString("base64"),"base64"];
        response.value.space=data.length;break;
      }
      case "future": {
        const data=Buffer.alloc(48,1);data.writeBigUInt64LE(1n,0);
        data.writeBigUInt64LE(BigInt(response.context.slot)+1n,8);
        response.value.data=[data.toString("base64"),"base64"];response.value.space=data.length;break;
      }
      default:assert.fail(`unknown epoch history fault ${epochHistoryFault}`);
    }
    result=response;
  }
  if ((epochBootstrapMode || admissionMode) && typeof result === "object" && result !== null && "error" in result)
    return { jsonrpc: "2.0", id: p.id, error: result.error } as TResponse;
  return { jsonrpc: "2.0", id: p.id, result } as TResponse;
};
const rpc = createSolanaRpcFromTransport(transport);
const otherRpc = createSolanaRpcFromTransport(async (config) =>
  transport(config),
);
const phase = process.argv[2],
  directory = process.argv[3];
const epochBootstrapMode = phase.startsWith("epoch-") || phase.startsWith("uncertain-epoch-");
const tokenProgram = address(process.argv[4]);
const aggregateMode=process.argv[6]??"direct";
const aggregate=aggregateMode!=="direct";
const cleanupMode = process.argv[7] ?? "independent";
const coldMode = cleanupMode === "cold";
// Prepared admission deploys the offline-prepared v3 instruction instead of a hand-built v2 one.
const preparedMode = cleanupMode === "prepared-admission";
const admissionMode = cleanupMode === "admission" || preparedMode;
const miningBudgetMode = cleanupMode === "budget" || cleanupMode === "budget-atomic";
const miningBudget = { maximumFeeLamports: 100_000n, maximumRentLamports: 100_000_000n, reserveLamports: 1_000_000n };
const epochReplacement = cleanupMode === "epoch-early-expiry" || cleanupMode === "epoch-deadline";
const epochNumber = epochReplacement && ["uncertain-epoch-seed","epoch-finalized-read","epoch-idempotent"].includes(phase) ? 2n : 1n;
const atomicCleanup = cleanupMode !== "independent" && cleanupMode !== "budget" && cleanupMode !== "epoch-boundary";
const paid = process.argv[5] !== "direct";
const detached = process.argv[5] === "detached";
const pdaMode=process.argv[5]==="pda";
const controller=address("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");
const checkpointFilename = aggregate?"aggregate-v1.json":pdaMode?"pda-paid-tip-v1.json":paid ? "paid-tip-v1.json" : "journey.json";
const payee:Address|null=pdaMode && tokenProgram===address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")?null:address("11111111111111111111111111111111");
type TrustedAdmissionInputs = {
  version: number; payer: string; genesis: string;
  programs: Record<"mining" | "gate" | "token" | "associated", {
    program: string; owner: string; artifactSha256?: string; artifact?: string; codeBase64: string; accountBase64: string;
    programData?: { address: string; accountBase64: string; upgradeAuthority: null };
  }>;
};
async function trustedAdmissionFixture(): Promise<{ payer: string; fileSha256: string; pins: NativeDeploymentAdmissionV1 }> {
  const path = join(directory,"trusted-deployment-inputs.json");
  const stat = await lstat(path);
  assert.ok(stat.isFile() && !stat.isSymbolicLink() && stat.uid === process.getuid?.() && (stat.mode & 0o077) === 0);
  // Separate host-provisioned artifact/constructor inputs, never an RPC response.
  const fileText = await readFile(path,"utf8");
  const input = JSON.parse(fileText) as TrustedAdmissionInputs;
  assert.equal(input.version,1); address(input.payer);
  assert.equal(input.genesis,getBase58Decoder().decode(new Uint8Array(32).fill(7)));
  const sha = (value: Uint8Array) => `0x${createHash("sha256").update(value).digest("hex")}`;
  // LiteSVM's embedded programs carry fixed artifact hashes. The locally built programs name the
  // exact-source build artifact the bank fixture installed; this process reads and hashes it itself.
  const artifactSha256 = async (selected: TrustedAdmissionInputs["programs"]["mining"]): Promise<string> => {
    assert.ok((selected.artifact === undefined) !== (selected.artifactSha256 === undefined),"exactly one artifact pin source");
    if (selected.artifactSha256 !== undefined) return selected.artifactSha256;
    assert.match(selected.artifact!,/^target\/deploy\/[a-z_]+\.so$/);
    return createHash("sha256").update(await readFile(resolve(selected.artifact!))).digest("hex");
  };
  const programPin = async (role: keyof TrustedAdmissionInputs["programs"], expected: Address): Promise<NativeExecutablePinV1> => {
    const selected = input.programs[role]; assert.equal(selected.program,expected);
    const artifact = await artifactSha256(selected);
    assert.match(artifact,/^[0-9a-f]{64}$/);
    const code = Buffer.from(selected.codeBase64,"base64");
    assert.equal(sha(code),`0x${artifact}`,"installed input must match independent pinned artifact SHA256 before any RPC");
    const data = selected.programData;
    if(data) assert.equal(data.upgradeAuthority,null);
    return { owner:address(selected.owner), accountSha256:sha(Buffer.from(selected.accountBase64,"base64")),
      codeSha256:`0x${artifact}`,...(data?{programData:{address:address(data.address),
        accountSha256:sha(Buffer.from(data.accountBase64,"base64")),upgradeAuthority:null}}:{}) };
  };
  const programs = { mining:await programPin("mining",PROGRAM),gate:await programPin("gate",TOKEN_GATE),
    token:await programPin("token",tokenProgram),associated:await programPin("associated",address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL")) };
  const founder = address(input.payer), identity = new Uint8Array(32).fill(42);
  const [currency,bump] = await getProgramDerivedAddress({programAddress:PROGRAM,
    seeds:[new TextEncoder().encode("native-currency"),new Uint8Array(getAddressEncoder().encode(founder)),identity]});
  const mint = await deriveNativeMintV2(currency,new Uint8Array(32).fill(7),TOKEN_GATE);
  const supply = (await getProgramDerivedAddress({programAddress:TOKEN_GATE,
    seeds:[new TextEncoder().encode("native-supply"),new Uint8Array(getAddressEncoder().encode(currency))]}))[0];
  const vector = JSON.parse(await readFile(resolve("../docs/specs/perp-mining-vectors/vectors.json"),"utf8")) as {modulus:{N:string}};
  const name = new Array<number>(64).fill(0),symbol = new Array<number>(16).fill(0);
  name.splice(0,10,...new TextEncoder().encode("Kit native"));symbol.splice(0,3,75,73,84);
  // This is an independent expected constructor descriptor, NOT injected SVM state.
  const expected: IdlAccounts<Solana>["nativeCurrency"] = {
    founder,identity:Array.from(identity),genesis:new Array<number>(32).fill(7),mint,supply,name,symbol,
    modulus:Array.from(Buffer.from(vector.modulus.N.slice(2),"hex")),epochBudget:5n,eraLength:2n,squarings:1000n,
    workWindow:10n,proofWindow:14n,earliestStart:0n,airdropCeiling:0n,minedLifetime:16n,minedTotal:0n,
    latestEpoch:0n,seededCount:0n,lastSeededEpoch:0n,bump,decimals:6,padding:new Array<number>(6).fill(0),
  };
  return {payer:input.payer,fileSha256:sha(Buffer.from(fileText,"utf8")),pins:{version:1,genesis:input.genesis,currency,mint,tokenProgram,decimals:6,
    // Prepared mode pins the prepared currency instead (admissionPins), so this descriptor's pin is unused there.
    immutableCurrencySha256:preparedMode ? nativeDeploymentCurrencyHashV1(expected)
      : await createdPin(currency,nativeDeploymentCurrencyHashV1(expected),expected),programs}};
}
/** The pin of a currency whose profile's earliest start (0) create_currency anchors at its own
 * clock (G-1): once created, the created currency checked field by field against the prediction;
 * before, the prediction at this scenario's current clock, where it is about to be created. */
async function createdPin(currency: Address, predicted: string, expected?: IdlAccounts<Solana>["nativeCurrency"]): Promise<string> {
  const created = await new Program<Solana>(idl, { rpc }).account.nativeCurrency.fetchNullable(currency, { commitment: "processed" });
  if (created.exists)
    return createdCurrencyAdmissionV1({ admission: { immutableCurrencySha256: predicted }, windows: { earliestStart: "0" } }, created.data);
  if (!expected) return predicted;
  return nativeDeploymentCurrencyHashV1({ ...expected, earliestStart: (await fetchSysvarClock(rpc)).unixTimestamp });
}
const trustedAdmission = admissionMode ? await trustedAdmissionFixture() : undefined;
const wallet = (await request("testWallet")) as { bytes: Array<number> };
const signer = await createKeyPairSignerFromBytes(new Uint8Array(wallet.bytes));
if(trustedAdmission) assert.equal(signer.address,trustedAdmission.payer);
// The founder signs the prepared bytes separately; preparation itself holds no signer.
const prepared = preparedMode ? await prepareNativeDeployment({ ...exampleProfile, founder: signer.address,
  tokenProgram, genesis: getBase58Decoder().decode(new Uint8Array(32).fill(7)) }) : undefined;
const admissionPins: NativeDeploymentAdmissionV1 | undefined = trustedAdmission && (prepared
  ? { ...prepared.admission, immutableCurrencySha256: await createdPin(prepared.currency, prepared.admission.immutableCurrencySha256),
    programs: trustedAdmission.pins.programs } : trustedAdmission.pins);
if (prepared && trustedAdmission) {
  // Independently derived fixture identities must agree with the prepared domain.
  for (const key of ["genesis","currency","mint","tokenProgram","decimals"] as const)
    assert.equal(prepared.admission[key],trustedAdmission.pins[key]);
}
const recipientWallet=detached?(await request("testRecipientWallet")) as {bytes:Array<number>}:wallet;
const recipientSigner=detached?await createKeyPairSignerFromBytes(new Uint8Array(recipientWallet.bytes)):signer;
const recipient=pdaMode?(await getProgramDerivedAddress({programAddress:controller,seeds:[new TextEncoder().encode("tip-recipient")]}))[0]:recipientSigner.address;
const program = new Program<Solana>(idl, { rpc });
const bytes = (a: Address) => getAddressEncoder().encode(a);
const pda = async (label: string, ...seeds: Array<Uint8Array>) =>
  (
    await getProgramDerivedAddress({
      programAddress: PROGRAM,
      seeds: [new TextEncoder().encode(label), ...seeds],
    })
  )[0];
const addressFile = join(directory, "addresses.json");
let addresses: { currency: Address; epoch: Address; mint: Address; voidEpoch?: Address };
async function submit(
  instruction: Instruction,
  extra: Array<KeyPairSigner> = [],
) {
  const blockhash = (await rpc.getLatestBlockhash().send()).value;
  const message = addSignersToTransactionMessage(
    extra,
    appendTransactionMessageInstructions(
      [instruction],
      setTransactionMessageLifetimeUsingBlockhash(
        blockhash,
        setTransactionMessageFeePayerSigner(
          signer,
          createTransactionMessage({ version: 0 }),
        ),
      ),
    ),
  );
  const tx = await signTransactionMessageWithSigners(message);
  await rpc
    .sendTransaction(getBase64EncodedWireTransaction(tx), {
      encoding: "base64",
    })
    .send();
}
if (phase === "setup-commit" || phase === "epoch-setup" || phase === "cold-setup" || phase === "admission-setup") {
  const currency = await pda(
    "native-currency",
    new Uint8Array(bytes(signer.address)),
    new Uint8Array(32).fill(42),
  );
  const epoch = await pda(
    "native-epoch",
    new Uint8Array(bytes(currency)),
    new Uint8Array(getU64Encoder().encode(1n)),
  );
  const vector = JSON.parse(
    await readFile(
      resolve("../docs/specs/perp-mining-vectors/vectors.json"),
      "utf8",
    ),
  ) as { modulus: { N: string } };
  const name = new Array<number>(64).fill(0);
  name.splice(0, 10, ...new TextEncoder().encode("Kit native"));
  const symbol = new Array<number>(16).fill(0);
  symbol.splice(0, 3, 75, 73, 84);
  const genesis = new Array<number>(32).fill(7);
  const mint = await deriveNativeMintV2(
    currency,
    new Uint8Array(genesis),
    TOKEN_GATE,
  );
  if (prepared) {
    assert.equal(prepared.currency,currency);assert.equal(prepared.mint,mint);
    await submit({ programAddress: prepared.instruction.programAddress, accounts: prepared.instruction.accounts,
      data: new Uint8Array(Buffer.from(prepared.instruction.dataBase64,"base64")) });
  } else await submit(
    program.instruction.createCurrencyV2(
      {
        identity: new Array<number>(32).fill(42),
        genesis,
        name,
        symbol,
        modulus: Array.from(Buffer.from(vector.modulus.N.slice(2), "hex")),
        decimals: 6,
        epochBudget: 5n,
        eraLength: 2n,
        squarings: 1000n,
        workWindow: 10n,
        proofWindow: 14n,
        earliestStart: 0n,
        airdropCeiling: 0n,
      },
      {
        accounts: {
          payer: signer.address,
          currency,
          mint,
          supply: (
            await getProgramDerivedAddress({
              programAddress: TOKEN_GATE,
              seeds: [
                new TextEncoder().encode("native-supply"),
                new Uint8Array(bytes(currency)),
              ],
            })
          )[0],
          tokenGateProgram: TOKEN_GATE,
          tokenProgram,
          systemProgram: address("11111111111111111111111111111111"),
        },
      },
    ),
  );
  if (phase === "setup-commit") {
  await submit(
    program.instruction.startEpoch(1n, {
      accounts: {
        payer: signer.address,
        currency,
        epoch,
        previousEpoch: PROGRAM,
        lastSeededEpoch: PROGRAM,
        slotHashes: address("SysvarS1otHashes111111111111111111111111111"),
        systemProgram: address("11111111111111111111111111111111"),
      },
    }),
  );
  const stored = (await program.account.nativeEpoch.fetch(epoch)).data;
  await request("testWarp", [stored.startTime + 1n]);
  await submit(
    program.instruction.fixSeed({
      accounts: {
        currency,
        epoch,
        slotHashes: address("SysvarS1otHashes111111111111111111111111111"),
      },
    }),
  );
  }
  addresses = { currency, epoch, mint };
  await writeFile(addressFile, JSON.stringify(addresses), { mode: 0o600 });
} else
  addresses = JSON.parse(
    await readFile(addressFile, "utf8"),
  ) as typeof addresses;
if(admissionMode) {
  assert.ok(trustedAdmission && admissionPins);assert.equal(addresses.currency,admissionPins.currency);assert.equal(addresses.mint,admissionPins.mint);
  if(phase === "admission-controls") {
    const pins = admissionPins;
    const boundaryRpcs = [{identity:"owned-IPC-a",rpc},{identity:"owned-IPC-b",rpc:otherRpc}] as const;
    const floor = await rpc.getSlot({commitment:"finalized"}).send();
    const options = {rpc,boundaryRpcs,currency:addresses.currency,deploymentAdmission:pins};
    const admitted = await admitNativeDeploymentV1(options,floor);
    assert.deepEqual(admitted,{minimumContextSlot:floor,ready_to_mine:false});
    const created = (await program.account.nativeCurrency.fetch(addresses.currency,{commitment:"finalized",minContextSlot:floor})).data;
    assert.equal(created.latestEpoch,0n);assert.equal(created.minedTotal,0n);
    assert.equal((await program.account.nativeEpoch.fetchNullable(addresses.epoch)).exists,false);
    assert.equal((await fetchMint(rpc,addresses.mint)).data.supply,0n);
    if (prepared) assert.equal((await rpc.getAccountInfo(prepared.airdrop,{encoding:"base64"}).send()).value?.owner,TOKEN_GATE,
      "the prepared v3 instruction also initialized its airdrop PDA");
    const missing = await pda("admission-missing",new Uint8Array(bytes(addresses.currency)));
    const batch = await rpc.getMultipleAccounts([addresses.currency,missing,addresses.currency],
      {commitment:"finalized",encoding:"base64",minContextSlot:floor}).send();
    assert.equal(batch.context.slot,floor);assert.ok(batch.value[0]);assert.equal(batch.value[1],null);
    assert.deepEqual(batch.value[0],batch.value[2],"batch preserves request order and duplicate identities");
    await assert.rejects(rpc.getMultipleAccounts([addresses.currency],
      {commitment:"finalized",encoding:"base64",minContextSlot:floor+1n}).send(),/Minimum context slot/);
    const invalid = structuredClone(pins);invalid.programs.mining.codeSha256=`0x${"00".repeat(32)}`;
    let signatures=0;const before=broadcasts;
    const counted={...signer,signTransactions:async()=>{signatures+=1;throw new Error("No signing before admission");}};
    const refused=join(directory,"admission-refused");
    await assert.rejects(stepNativeMiningV1({...options,deploymentAdmission:invalid,signer:counted,
      recipient,expectedGenesis:pins.genesis,directory:refused,minerExecutable:"/not-invoked",
      maximumPriorityMicroLamports:0n,miningBudget}),/program code hash differs/);
    assert.equal(signatures,0);assert.equal(broadcasts,before);
    await assert.rejects(lstat(refused),{code:"ENOENT"});
    await assert.rejects(lstat(join(directory,"cold-entry","mining","values")),{code:"ENOENT"});
  } else assert.equal(phase,"admission-setup");
  await request("testResult",[{phase,result:{kind:"real-owned-bank-admission-inputs-no-native-work",
    trustedFileSha256:trustedAdmission.fileSha256,pins:admissionPins}}]);
  input.close();process.stdin.unref();
} else
// SOURCE ONLY / UNRUN: the finite assembly owns the selection, not the test caller.
if (coldMode && (phase.startsWith("cold-") || phase.startsWith("uncertain-cold-"))) {
  const directoryRoot = join(directory, "cold-entry");
  const options = { rpc, boundaryRpcs: [{ identity: "synthetic-local-observation-a", rpc },
    { identity: "synthetic-local-observation-b", rpc: otherRpc }] as const,
    signer, currency: addresses.currency, recipient, directory: directoryRoot,
    expectedGenesis: await rpc.getGenesisHash().send(), minerExecutable: resolve("../perp_miner/build/perp-miner"),
    maximumPriorityMicroLamports: 0n, miningBudget, recoverRent: true, cleanupMode: "atomic-direct-v1" as const };
  const noWork = async () => {
    await assert.rejects(lstat(join(directoryRoot,"mining","values")), {code:"ENOENT"});
    const selection=JSON.parse(await readFile(join(directoryRoot,"active-epoch-v1.json"),"utf8"));
    assert.equal(selection.selected,undefined);
  };
  let result: unknown;
  if (phase === "cold-setup") {
    assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch,0n);
    await assert.rejects(program.account.nativeEpoch.fetch(addresses.epoch));
    for(const [label,policy,pattern] of [
      ["fee",{...miningBudget,maximumFeeLamports:1n},/fee exceeds caller cap/],
      ["funds",{...miningBudget,reserveLamports:10_000_000_000n},/cannot cover exact fee/],
      ["rent",{...miningBudget,maximumRentLamports:0n},/rent is unavailable or exceeds/],
    ] as const) {
      let signatures=0;const before=broadcasts;
      const counted={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
        signatures+=1;return signer.signTransactions(...args);
      }};
      const refused=join(directory,`cold-refused-${label}`);
      await assert.rejects(stepNativeMiningV1({...options,signer:counted,directory:refused,miningBudget:policy}),pattern);
      assert.equal(signatures,0);assert.equal(broadcasts,before);
      await assert.rejects(lstat(join(refused,"mining")),{code:"ENOENT"});
      const checkpoint=JSON.parse(await readFile(join(refused,"bootstrap","epoch-bootstrap-v1.json"),"utf8"));
      assert.equal(checkpoint.pending,undefined);assert.deepEqual(checkpoint.completedActions,[]);
    }
    const unknownDirectory=join(directory,"cold-unknown-fee");
    miningBudgetUnavailableMethod="getFeeForMessage";
    const beforeUnknown=broadcasts;
    try {
      await assert.rejects(stepNativeMiningV1({...options,directory:unknownDirectory}),/observation unavailable/);
    } finally { miningBudgetUnavailableMethod=undefined; }
    assert.equal(broadcasts,beforeUnknown);
    await assert.rejects(lstat(join(unknownDirectory,"mining")),{code:"ENOENT"});
    const unsigned=JSON.parse(await readFile(join(unknownDirectory,"bootstrap","epoch-bootstrap-v1.json"),"utf8"));
    assert.equal(unsigned.pending,undefined);assert.deepEqual(unsigned.completedActions,[]);
    result={createdWithoutEpoch:true,noWorkOrTransactionSignatureOnBudgetRefusal:true};
  } else if(phase === "uncertain-cold-start" || phase === "uncertain-cold-seed") {
    if(phase === "uncertain-cold-seed") await request("testEpochHashes",["available"]);
    await request("testDropNextSendResponse");
    await stepNativeMiningV1(options);
    assert.fail("actual committed bootstrap response must be lost after the fsynced wire");
  } else if(phase === "cold-after-start") {
    const before=broadcasts;
    let next=await stepNativeMiningV1(options);assert.equal(next.phase,"bootstrap");
    if(next.phase!=="bootstrap")assert.fail("no mining while pending bootstrap reconciles");
    assert.equal(next.bootstrap.state,"pending");await noWork();
    next=await stepNativeMiningV1(options);assert.equal(next.phase,"bootstrap");
    if(next.phase!=="bootstrap")assert.fail("starting block has not advanced");
    assert.equal(next.bootstrap.state,"waiting-starting-block");await noWork();
    await request("testEpochHashes",["missing"]);
    next=await stepNativeMiningV1(options);assert.equal(next.phase,"bootstrap");
    if(next.phase!=="bootstrap")assert.fail("missing starting hash is not a seed");
    assert.equal(next.bootstrap.state,"waiting-starting-hash");await noWork();
    assert.equal(broadcasts,before);
    const failedRoot=join(directory,"cold-retained-bootstrap-failure");
    await mkdir(join(failedRoot,"bootstrap"),{recursive:true,mode:0o700});
    const selectedText=await readFile(join(directoryRoot,"active-epoch-v1.json"),"utf8");
    await writeFile(join(failedRoot,"active-epoch-v1.json"),selectedText,{mode:0o600});
    const failed=JSON.parse(await readFile(join(directoryRoot,"bootstrap","epoch-bootstrap-v1.json"),"utf8"));
    failed.failure="controlled retained bootstrap failure";
    await writeFile(join(failedRoot,"bootstrap","epoch-bootstrap-v1.json"),JSON.stringify(failed),{mode:0o600});
    await assert.rejects(stepNativeMiningV1({...options,directory:failedRoot}),/Retained epoch transaction failure/);
    await assert.rejects(lstat(join(failedRoot,"mining")),{code:"ENOENT"});
    assert.equal(broadcasts,before);result=next;
  } else if(phase === "cold-seeded") {
    const first=await stepNativeMiningV1(options);assert.equal(first.phase,"bootstrap");
    await noWork();
    const beforeCommit=broadcasts;
    const next=await stepNativeMiningV1(options);assert.equal(next.phase,"mining");
    if(next.phase!=="mining")assert.fail("actual finalized seed must hand off");
    assert.equal(next.epoch,addresses.epoch);assert.equal(next.state,"pending");assert.equal(next.ready_to_mine,false);
    assert.equal(broadcasts,beforeCommit+1,"one commitment wire is broadcast before its finalized receipt is observed");
    const journalFile=join(directoryRoot,"mining","journey.json");
    const pendingCommit=JSON.parse(await readFile(journalFile,"utf8"));
    assert.ok(pendingCommit.pending,"initial commitment stays journaled until finalized observation");
    assert.equal(pendingCommit.pending.action,"commit");
    assert.equal(typeof pendingCommit.pending.signature,"string");assert.ok(pendingCommit.pending.signature.length>0);
    assert.equal(typeof pendingCommit.pending.wireBase64,"string");assert.ok(pendingCommit.pending.wireBase64.length>0);
    assert.deepEqual(pendingCommit.completedActions,[]);assert.ok(pendingCommit.commitment);
    const savedWire=getTransactionDecoder().decode(getBase64Encoder().encode(pendingCommit.pending.wireBase64));
    const savedSignature=getSignatureFromTransaction(savedWire);
    assert.equal(savedSignature,pendingCommit.pending.signature,"the status query identifies the exact fsynced wire");
    const approvedSelection=JSON.parse(await readFile(join(directoryRoot,"active-epoch-v1.json"),"utf8")).selected;
    const status=await rpc.getSignatureStatuses([savedSignature],{searchTransactionHistory:true}).send();
    assert.equal(status.value[0]?.confirmationStatus,"finalized");assert.equal(status.value[0]?.err,null);
    const beforeRetirement=JSON.parse(await readFile(journalFile,"utf8"));
    assert.deepEqual(beforeRetirement.pending,pendingCommit.pending,"observation does not replace the fsynced signed wire");
    const retired=await stepNativeMiningV1(options);assert.equal(retired.phase,"mining");
    if(retired.phase!=="mining")assert.fail("finalized commitment retirement stays with the selected epoch");
    assert.equal(retired.state,"submitted");assert.equal(retired.epoch,addresses.epoch);
    const retiredJournal=JSON.parse(await readFile(journalFile,"utf8"));
    assert.equal(retiredJournal.pending,undefined);assert.deepEqual(retiredJournal.completedActions,["commit"]);
    assert.equal(retiredJournal.commitment,pendingCommit.commitment);
    assert.ok(BigInt(retiredJournal.minimumContextSlot)>=status.value[0]!.slot);
    assert.equal(broadcasts,beforeCommit+1,"finalized retirement must not rebroadcast or prepare a replacement");
    assert.deepEqual(JSON.parse(await readFile(join(directoryRoot,"active-epoch-v1.json"),"utf8")).selected,approvedSelection);
    const committed=await stepNativeMiningV1(options);assert.equal(committed.phase,"mining");
    if(committed.phase!=="mining")assert.fail("selected commitment must remain on its old epoch");
    assert.equal(committed.state,"committed");assert.equal(committed.epoch,addresses.epoch);
    assert.equal(broadcasts,beforeCommit+1,"account-driven commitment confirmation adds no send");
    const confirmedJournal=JSON.parse(await readFile(journalFile,"utf8"));
    assert.equal(confirmedJournal.pending,undefined);assert.deepEqual(confirmedJournal.completedActions,["commit"]);
    assert.equal(confirmedJournal.commitment,pendingCommit.commitment);
    const selected=JSON.parse(await readFile(join(directoryRoot,"active-epoch-v1.json"),"utf8"));
    const epoch=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
    assert.equal(selected.selected.epoch,addresses.epoch);assert.equal(selected.selected.number,"1");
    assert.equal(selected.selected.seed,Buffer.from(epoch.seed).toString("hex"));
    assert.ok(BigInt(selected.minimumContextSlot)>0n);
    const journey=JSON.parse(await readFile(join(directoryRoot,"mining","journey.json"),"utf8"));
    assert.equal(journey.completedActions.filter((action:string)=>action==="commit").length,1);
    assert.ok(BigInt(journey.minimumContextSlot)>=BigInt(selected.minimumContextSlot));
    const bootstrap=JSON.parse(await readFile(join(directoryRoot,"bootstrap","epoch-bootstrap-v1.json"),"utf8"));
    assert.deepEqual(bootstrap.completedActions,["epoch-start:1","epoch-seed:1"]);
    result=next;
  } else assert.fail(`unknown cold bootstrap phase ${phase}`);
  await request("testResult",[{phase,result}]);input.close();process.stdin.unref();
} else if (epochBootstrapMode) {
  const bootstrapDirectory = join(directory, "epoch-bootstrap");
  const options = { rpc, signer, currency: addresses.currency,
    expectedGenesis: await rpc.getGenesisHash().send(), directory: bootstrapDirectory,
    maximumPriorityMicroLamports: 0n, maximumTransactionFeeLamports: 100_000n,
    maximumEpochRentLamports: 10_000_000n, balanceReserveLamports: 1_000_000n };
  const checkpoint = async () => JSON.parse(await readFile(join(bootstrapDirectory,"epoch-bootstrap-v1.json"),"utf8")) as {
    completedActions:Array<string>; minimumContextSlot?:string; pending?:{action:string;wireBase64:string;signature:string};
  };
  const noMiningValues = async () => {
    await assert.rejects(lstat(join(bootstrapDirectory,"values")),{code:"ENOENT"});
  };
  let result: unknown;
  if (phase === "epoch-setup") {
    assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch,0n);
    await assert.rejects(program.account.nativeEpoch.fetch(addresses.epoch));
    result = { createdWithoutEpoch:true };
  } else if (phase === "epoch-no-sign") {
    for (const [label,policy,pattern] of [
      ["fee",{maximumTransactionFeeLamports:1n},/fee exceeds caller cap/],
      ["funds",{balanceReserveLamports:10_000_000_000n},/cannot cover exact fee/],
      ["rent",{maximumEpochRentLamports:0n},/rent is unavailable or exceeds/],
    ] as const) {
      let signatures=0;
      const counted={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
        signatures+=1;return signer.signTransactions(...args);
      }};
      const before=broadcasts;
      const badDirectory=join(directory,`epoch-refused-${label}`);
      await assert.rejects(stepNativeEpochV1({...options,...policy,signer:counted,directory:badDirectory}),pattern);
      assert.equal(signatures,0);assert.equal(broadcasts,before);
      const journal=JSON.parse(await readFile(join(badDirectory,"epoch-bootstrap-v1.json"),"utf8"));
      assert.equal(journal.pending,undefined);assert.deepEqual(journal.completedActions,[]);
      await assert.rejects(lstat(join(badDirectory,"values")),{code:"ENOENT"});
      console.error(JSON.stringify({epoch_budget_refusal:{tokenProgram,label,signatures,broadcasts:broadcasts-before}}));
    }
    result={noSignatureOrBroadcast:true};
  } else if (phase === "uncertain-epoch-start" || phase === "uncertain-epoch-seed"
    || phase === "uncertain-epoch-first-seed" || phase === "uncertain-epoch-replace") {
    if (phase === "uncertain-epoch-seed" || phase === "uncertain-epoch-first-seed")
      await request("testEpochHashes",["available"]);
    if (phase === "uncertain-epoch-replace") {
      const old=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
      await writeFile(join(directory,"epoch-before-replacement.json"),JSON.stringify(old,
        (_,value:unknown)=>typeof value==="bigint"?value.toString():value),{mode:0o600});
      await request("testEpochHashes",[cleanupMode==="epoch-deadline"?"deadline":"expired"]);
      for(const [label,policy,pattern] of [
        ["fee",{maximumTransactionFeeLamports:1n},/fee exceeds caller cap/],
        ["funds",{balanceReserveLamports:10_000_000_000n},/cannot cover exact fee/],
        ["rent",{maximumEpochRentLamports:0n},/rent is unavailable or exceeds/],
      ] as const) {
        let signatures=0;const before=broadcasts;
        const counted={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
          signatures+=1;return signer.signTransactions(...args);
        }};
        const badDirectory=join(directory,`replacement-refused-${label}`);
        await assert.rejects(stepNativeEpochV1({...options,...policy,signer:counted,directory:badDirectory}),pattern);
        assert.equal(signatures,0);assert.equal(broadcasts,before);
        const journal=JSON.parse(await readFile(join(badDirectory,"epoch-bootstrap-v1.json"),"utf8"));
        assert.equal(journal.pending,undefined);assert.deepEqual(journal.completedActions,[]);
        await assert.rejects(lstat(join(badDirectory,"values")),{code:"ENOENT"});
        assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch,1n);
        console.error(JSON.stringify({replacement_budget_refusal:{tokenProgram,label,signatures,broadcasts:broadcasts-before}}));
      }
    }
    await request("testDropNextSendResponse");
    await stepNativeEpochV1(options);
    assert.fail("lost committed response must kill this process after the fsynced journal");
  } else if (phase === "epoch-after-start") {
    const previous=await checkpoint();assert.equal(previous.pending?.action,"epoch-start:1");
    const before=broadcasts;
    assert.equal((await stepNativeEpochV1(options)).state,"pending","retire finalized pending before account-driven decision");
    const next=await stepNativeEpochV1(options);assert.equal(next.state,"waiting-starting-block");
    assert.equal(next.ready_to_mine,false);assert.equal(broadcasts,before);
    const currency=(await program.account.nativeCurrency.fetch(addresses.currency)).data;
    assert.equal(currency.latestEpoch,1n);assert.equal(currency.seededCount,0n);
    const epoch=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
    assert.ok(new Uint8Array(epoch.seed).every(value=>value===0));
    const competing=await stepNativeEpochV1({...options,directory:join(directory,"competing-bootstrap")});
    assert.equal(competing.state,"waiting-starting-block");assert.equal(broadcasts,before);
    const journal=await checkpoint();assert.equal(journal.pending,undefined);
    assert.deepEqual(journal.completedActions,["epoch-start:1"]);
    result=next;
  } else if (phase === "epoch-hash-controls") {
    const before=broadcasts;
    let signatures=0;
    const counted={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
      signatures+=1;return signer.signTransactions(...args);
    }};
    // The original expired-history WAIT assertion is retained in frozen3a/8b;
    // replacement now has its own distinguishing transaction/restart phases.
    for (const mode of ["missing","zero-equality","empty"] as const) {
      const history=await request("testEpochHashes",[mode]) as {startSlot:number;oldestRetainedSlot:number|null;currentSlot:number};
      assert.ok(history.currentSlot>history.startSlot);
      if(mode==="missing")assert.ok(history.oldestRetainedSlot!==null && history.oldestRetainedSlot<history.startSlot);
      if(mode==="zero-equality")assert.equal(history.oldestRetainedSlot,history.startSlot);
      if(mode==="empty")assert.equal(history.oldestRetainedSlot,null);
      assert.equal(await rpc.getBlock(BigInt(history.startSlot)).send(),null,"null block lookup does not prove expiry");
      const next=await stepNativeEpochV1({...options,signer:counted});
      assert.equal(next.state,"waiting-starting-hash");assert.equal(next.ready_to_mine,false);
      assert.equal(broadcasts,before);assert.equal(signatures,0);
      assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch,1n);
      console.error(JSON.stringify({epoch_history_refusal:{tokenProgram,mode,history,result:next}}));
    }
    await request("testEpochHashes",["missing"]);
    for (const fault of ["null","owner","executable","space","context","encoding","count","future"]) {
      epochHistoryFault=fault;
      try {await assert.rejects(stepNativeEpochV1({...options,signer:counted}),/Finalized.*SlotHashes/);}
      finally {epochHistoryFault=undefined;}
      assert.equal(broadcasts,before);assert.equal(signatures,0);
      assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch,1n);
      console.error(JSON.stringify({epoch_history_observation_refusal:{tokenProgram,fault,signatures,broadcasts:broadcasts-before}}));
    }
    result={ambiguousHistoryNeverReplaces:true};
  } else if (phase === "epoch-first-seeded") {
    assert.equal((await checkpoint()).pending?.action,"epoch-seed:1");
    const before=broadcasts;
    assert.equal((await stepNativeEpochV1(options)).state,"pending");
    assert.equal((await stepNativeEpochV1(options)).state,"seeded-epoch");
    assert.equal((await program.account.nativeCurrency.fetch(addresses.currency)).data.seededCount,1n);
    assert.equal(broadcasts,before);
    result={firstEpochSeededBeforeDeadline:true};
  } else if (phase === "epoch-after-replace") {
    assert.equal((await checkpoint()).pending?.action,"epoch-start:2");
    const before=broadcasts;
    assert.equal((await stepNativeEpochV1(options)).state,"pending");
    const oldAddress=addresses.epoch;
    const old=(await program.account.nativeEpoch.fetch(oldAddress)).data;
    const beforeOld=await readFile(join(directory,"epoch-before-replacement.json"),"utf8");
    assert.equal(JSON.stringify(old,(_,value:unknown)=>typeof value==="bigint"?value.toString():value),beforeOld);
    const nextAddress=await pda("native-epoch",new Uint8Array(bytes(addresses.currency)),
      new Uint8Array(getU64Encoder().encode(2n)));
    const next=(await program.account.nativeEpoch.fetch(nextAddress)).data;
    if(cleanupMode==="epoch-early-expiry") {
      assert.ok(next.startTime<old.commitDeadline);assert.ok(new Uint8Array(old.seed).every(value=>value===0));
    } else {
      assert.equal(next.startTime,old.commitDeadline);assert.ok(next.startTime<old.proofDeadline);
      assert.ok(new Uint8Array(old.seed).some(Boolean),"new start preserves seeded old proof window");
    }
    const currency=(await program.account.nativeCurrency.fetch(addresses.currency)).data;
    assert.equal(currency.latestEpoch,2n);assert.equal(currency.seededCount,cleanupMode==="epoch-deadline"?1n:0n);
    const place=currency.seededCount+1n;
    assert.equal(next.budget,currency.epochBudget>>((place-1n)/currency.eraLength));
    assert.equal(old.count,0n);assert.equal(old.collectedCount,0n);assert.equal(currency.minedTotal,0n);
    addresses={...addresses,epoch:nextAddress,voidEpoch:oldAddress};
    await writeFile(addressFile,JSON.stringify(addresses),{mode:0o600});
    assert.equal((await stepNativeEpochV1(options)).state,"waiting-starting-block");
    assert.equal((await stepNativeEpochV1({...options,directory:join(directory,"replacement-competitor")})).state,"waiting-starting-block");
    assert.equal(broadcasts,before);
    result={replacedEpoch:oldAddress,currentEpoch:nextAddress,oldProofDeadline:old.proofDeadline};
  } else if (phase === "epoch-finalized-read") {
    const previous=await checkpoint();assert.equal(previous.pending?.action,`epoch-seed:${epochNumber}`);
    const before=broadcasts;
    assert.equal((await stepNativeEpochV1(options)).state,"pending");
    const floor=BigInt((await checkpoint()).minimumContextSlot??"0");
    await request("testFinalizedBeforeCollection",[true]);
    await assert.rejects(stepNativeEpochV1(options),/Minimum context slot|durable fence/);
    assert.ok(BigInt((await checkpoint()).minimumContextSlot??"0")>=floor);
    await request("testFinalizedBeforeCollection",[false]);
    const next=await stepNativeEpochV1(options);
    assert.equal(next.state,"seeded-epoch");assert.equal(next.nextAction,"open-single-epoch");
    assert.equal(next.epoch,addresses.epoch);assert.equal(next.epochNumber,epochNumber.toString());assert.equal(next.ready_to_mine,false);
    const epoch=(await program.account.nativeEpoch.fetch(addresses.epoch,{commitment:"finalized",minContextSlot:floor})).data;
    assert.equal(epoch.currency,addresses.currency);assert.equal(epoch.number,epochNumber);
    assert.ok(new Uint8Array(epoch.seed).some(Boolean));assert.equal(broadcasts,before);
    result=next;
  } else if (phase === "epoch-idempotent") {
    const before=broadcasts;
    const first=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
    for(const callerDirectory of [bootstrapDirectory,join(directory,"competing-bootstrap")]) {
      const next=await stepNativeEpochV1({...options,directory:callerDirectory});
      assert.equal(next.state,"seeded-epoch");assert.equal(next.epoch,addresses.epoch);
    }
    const latest=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
    assert.deepEqual(latest,first);assert.equal(broadcasts,before);
    const currency=(await program.account.nativeCurrency.fetch(addresses.currency)).data;
    assert.equal(currency.latestEpoch,epochNumber);
    assert.equal(currency.seededCount,cleanupMode==="epoch-deadline"?2n:1n);assert.equal(currency.lastSeededEpoch,epochNumber);
    assert.equal(currency.minedTotal,0n);assert.equal(latest.count,0n);assert.equal(latest.collectedCount,0n);
    assert.equal((await fetchMint(rpc,addresses.mint)).data.supply,0n);
    const journal=await checkpoint();assert.equal(journal.pending,undefined);
    assert.deepEqual(journal.completedActions,epochReplacement
      ? ["epoch-start:1",...(cleanupMode==="epoch-deadline"?["epoch-seed:1"]:[]),"epoch-start:2","epoch-seed:2"]
      : ["epoch-start:1","epoch-seed:1"]);
    await assert.rejects(stepNativeEpochV1({...options,expectedGenesis:address("11111111111111111111111111111111")}),/genesis differs/);
    const otherWallet=await request("testRecipientWallet") as {bytes:Array<number>};
    const otherSigner=await createKeyPairSignerFromBytes(new Uint8Array(otherWallet.bytes));
    await assert.rejects(stepNativeEpochV1({...options,signer:otherSigner}),/binding differs/);
    assert.equal(broadcasts,before);
    result={seededIdempotentNoMint:true};
  } else assert.fail(`unknown finite epoch phase ${phase}`);
  await noMiningValues();
  await request("testResult",[{phase,result}]);
  input.close();process.stdin.unref();
} else {
const journeyDirectory = coldMode ? join(directory,"cold-entry","mining") : join(
  directory,
  phase === "expired-new-worker" ? "expired-journey" : "journey",
);
const storedEpoch=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
const tipDomain={genesis:new Uint8Array(32).fill(7),miningProgram:PROGRAM,
  currency:addresses.currency,epoch:addresses.epoch,number:storedEpoch.number,recipient};
const signConsent=async(amount:bigint,route:Address|null)=>Uint8Array.from(await signBytes(recipientSigner.keyPair.privateKey,
  nativeTipAuthorizationHashV1(tipDomain,amount,route)));
const detachedConsent=detached?await signConsent(2n,payee):undefined;
const controllerCall=(cpi:Instruction,flags:readonly number[]):Instruction=>({
  ...cpi,programAddress:controller,data:Uint8Array.from([...cpi.data??[],...flags]),
  accounts:[...(cpi.accounts??[]).map(account=>account.address===recipient?{...account,role:0}:account),{address:PROGRAM,role:0}],
});
const pdaAuthorization=pdaMode?{controller,rootAdmissionInstruction:(accounts:NativePdaRootTipAccountsV1,tip:bigint,route:Address|null)=>
  controllerCall(buildNativePdaRootTipConsentCpiV1(program,recipient,tip,route,accounts),[1,0]),admissionInstruction:(accounts:NativePdaTipAccountsV1,tip:bigint,route:Address|null)=>
  controllerCall(buildNativePdaTipConsentCpiV1(program,recipient,tip,route,accounts),[1,0])}:undefined;
const aggregatePlan:NativeAggregatePlanV1=aggregateMode==="leaves"?{kind:"leaves",position:1n,commitments:[new Uint8Array(32).fill(9),null,new Uint8Array(32).fill(9)]}:
  {kind:"root",position:(1n<<24n)-1n,siblings:Array.from({length:24},(_,index)=>new Uint8Array(32).fill(index+1))};
const clientOptions: NativeClientOptions={
  rpc,boundaryRpcs:[{identity:"synthetic-local-observation-a",rpc},{identity:"synthetic-local-observation-b",rpc:otherRpc}] as const,
  signer,currency:addresses.currency,epoch:addresses.epoch,recipient,directory:journeyDirectory,
  minerExecutable:resolve("../perp_miner/build/perp-miner"),maximumPriorityMicroLamports:0n,recoverRent:true,
  ...(miningBudgetMode ? {miningBudget} : {}),
  ...(atomicCleanup ? {cleanupMode:"atomic-direct-v1" as const} : {}),
  ...(paid?{paidTip:{amount:2n,payee,...(detachedConsent?{detachedConsent}:{}),...(pdaAuthorization?{pdaAuthorization}:{})}}:{}),
};
// SOURCE ONLY / UNRUN: actual bank quotes, no forged Mine/Token state.
if (miningBudgetMode && phase === "setup-commit") {
  for (const [label, policy, pattern] of [
    ["rent", { ...miningBudget, maximumRentLamports: 0n }, /rent exceeds mining budget/],
    ["funds", { ...miningBudget, reserveLamports: 10_000_000_000n }, /cannot cover mining fee\/rent\/reserve/],
  ] as const) {
    let signatures = 0;
    const counted = { ...signer, signTransactions: async (...args: Parameters<typeof signer.signTransactions>) => {
      signatures += 1; return signer.signTransactions(...args);
    } };
    const badDirectory = join(directory, `mining-budget-${label}`), before = broadcasts;
    const invalid = await NativeMiningClient.open({ ...clientOptions, signer: counted,
      directory: badDirectory, miningBudget: policy });
    await assert.rejects(invalid.tick(), pattern);
    assert.equal(signatures, 0); assert.equal(broadcasts, before);
    await assert.rejects(lstat(join(badDirectory, "values")), { code: "ENOENT" });
    await assert.rejects(lstat(join(badDirectory, checkpointFilename)), { code: "ENOENT" });
    console.error(JSON.stringify({mining_budget_prework_refusal:{label,tokenProgram,signatures,broadcasts:broadcasts-before,valuesAbsent:true}}));
  }
  for (const method of ["getMinimumBalanceForRentExemption", "getBalance"]) {
    let signatures = 0;
    const counted = { ...signer, signTransactions: async (...args: Parameters<typeof signer.signTransactions>) => {
      signatures += 1; return signer.signTransactions(...args);
    } };
    const badDirectory = join(directory, `mining-budget-unavailable-${method}`), before = broadcasts;
    const invalid = await NativeMiningClient.open({ ...clientOptions, signer: counted, directory: badDirectory });
    miningBudgetUnavailableMethod = method;
    try { await assert.rejects(invalid.tick(), /budget observation unavailable/); }
    finally { miningBudgetUnavailableMethod = undefined; }
    assert.equal(signatures, 0); assert.equal(broadcasts, before);
    await assert.rejects(lstat(join(badDirectory, "values")), { code: "ENOENT" });
    await assert.rejects(lstat(join(badDirectory, checkpointFilename)), { code: "ENOENT" });
  }
  let signAttempts = 0;
  const modifying = { ...signer, modifyAndSignTransactions: async () => {
    signAttempts += 1; throw new Error("refused modifying signer must not run");
  } };
  const refusedDirectory = join(directory, "mining-budget-signer");
  for (const policy of [
    { ...miningBudget, maximumFeeLamports: 0n },
    { ...miningBudget, maximumRentLamports: -1n },
    { ...miningBudget, reserveLamports: 1n << 64n },
  ]) await assert.rejects(NativeMiningClient.open({ ...clientOptions, miningBudget: policy,
    directory: refusedDirectory }), /native u64 rent\/reserve limits/);
  await assert.rejects(NativeMiningClient.open({ ...clientOptions, signer: modifying,
    directory: refusedDirectory }), /immutable partial signer/);
  const callback = () => { throw new Error("unbounded controller must not run"); };
  await assert.rejects(NativeMiningClient.open({ ...clientOptions, directory: refusedDirectory,
    paidTip: { amount: 1n, payee: null, pdaAuthorization: { controller: PROGRAM,
      admissionInstruction: callback } } }), /PDA controller debit is unbounded/);
  assert.equal(signAttempts, 0);
  await assert.rejects(lstat(refusedDirectory), { code: "ENOENT" });
}
if(detached && phase==="setup-commit") {
  const digest=nativeTipAuthorizationHashV1(tipDomain,2n,payee);
  const wrongDomains=[{...tipDomain,genesis:new Uint8Array(32)}, {...tipDomain,miningProgram:address("11111111111111111111111111111111")},
    {...tipDomain,currency:addresses.epoch},{...tipDomain,epoch:addresses.currency},
    {...tipDomain,number:storedEpoch.number+1n},{...tipDomain,recipient:signer.address}];
  const invalidConsents=[new Uint8Array(64),new Uint8Array(63),
    Uint8Array.from(await signBytes(signer.keyPair.privateKey,digest)),
    await signConsent(1n,payee),await signConsent(2n,null),
    ...await Promise.all(wrongDomains.map(async domain=>Uint8Array.from(await signBytes(recipientSigner.keyPair.privateKey,
      nativeTipAuthorizationHashV1(domain,2n,payee)))))];
  let signs=0;
  const countedSigner={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
    signs+=1;return signer.signTransactions(...args);
  }};
  for(const [index,consent] of invalidConsents.entries()) {
    const badDirectory=join(directory,`invalid-consent-${index}`);
    const before=broadcasts;
    let refusal:unknown;
    try {
      const invalid=await NativeMiningClient.open({...clientOptions,signer:countedSigner,directory:badDirectory,
        paidTip:{amount:2n,payee,detachedConsent:consent}});
      await invalid.tick();
    }catch(error){refusal=error;}
    const workerStarted=await lstat(join(badDirectory,"values")).then(()=>true,error=>{
      if(error && typeof error==="object" && "code" in error && error.code==="ENOENT")return false;
      throw error instanceof Error?error:new Error(String(error));
    });
    console.error(JSON.stringify({invalid_consent_before_work:{case:index,workerStarted,broadcasts:broadcasts-before,
      signatures:signs,refused:refusal instanceof Error?refusal.message:null}}));
    assert.ok(refusal instanceof Error && /consent/.test(refusal.message),"invalid detached consent must refuse BEFORE work");
    assert.equal(workerStarted,false);assert.equal(broadcasts,before);assert.equal(signs,0);
  }
}
if(paid && !detached && !pdaMode && phase==="setup-commit") {
  let signs=0;
  const transactionOnly={address:signer.address,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{
    signs+=1;return signer.signTransactions(...args);
  }};
  const other=(await request("testRecipientWallet")) as {bytes:Array<number>};
  const wrongKey=await createKeyPairSignerFromBytes(new Uint8Array(other.bytes));
  const digest=nativeTipAuthorizationHashV1(tipDomain,2n,payee);
  const signatures=[await signBytes(wrongKey.keyPair.privateKey,digest),await signBytes(signer.keyPair.privateKey,
    nativeTipAuthorizationHashV1(tipDomain,1n,payee))];
  const mutatingSigner={...transactionOnly,signMessages:async(messages:readonly SignableMessage[])=>{
    const content=messages[0].content;
    new Uint8Array(content.buffer,content.byteOffset,content.byteLength).fill(0);
    return [{[signer.address]:await signBytes(signer.keyPair.privateKey,content)}];
  }};
  const invalidSigners=[mutatingSigner,transactionOnly,...signatures.map(signature=>({...transactionOnly,
    signMessages:async()=>[{[signer.address]:signature}]})),
    {...transactionOnly,signMessages:async()=>[{}]}];
  for(const [index,invalidSigner] of invalidSigners.entries()) {
    const before=broadcasts;
    const badDirectory=join(directory,`invalid-self-${index}`);
    let refusal:unknown;
    try {
      const invalid=await NativeMiningClient.open({...clientOptions,signer:invalidSigner,directory:badDirectory});
      await invalid.tick();
    }catch(error){refusal=error;}
    const workerStarted=await lstat(join(badDirectory,"values")).then(()=>true,error=>{
      if(error && typeof error==="object" && "code" in error && error.code==="ENOENT")return false;
      throw error instanceof Error?error:new Error(String(error));
    });
    console.error(JSON.stringify({invalid_self_before_work:{case:index,workerStarted,transactionSignatures:signs,
      broadcasts:broadcasts-before,refused:refusal instanceof Error?refusal.message:null}}));
    assert.ok(refusal instanceof Error && /authorization|consent/.test(refusal.message),"self requires actual exact-terms authorization BEFORE computation");
    assert.equal(workerStarted,false);assert.equal(signs,0);assert.equal(broadcasts,before);
  }
}
if(pdaMode && phase==="setup-commit") {
  const before=broadcasts;let signs=0;
  const counted={...signer,signTransactions:async(...args:Parameters<typeof signer.signTransactions>)=>{signs++;return signer.signTransactions(...args);}};
  const missingDirectory=join(directory,"missing-prework");
  const missing=await NativeMiningClient.open({...clientOptions,signer:counted,directory:missingDirectory});
  await assert.rejects(missing.tick(),/Finalized PDA pre-work consent is absent/);
  assert.equal(signs,0);assert.equal(broadcasts,before);
  assert.equal(await lstat(join(missingDirectory,"values")).then(()=>true,()=>false),false);
  console.error(JSON.stringify({pda_missing_prework:{signatures:signs,broadcasts:broadcasts-before,workerStarted:false}}));
  const receipt=await deriveNativePdaWorkConsentV1(PROGRAM,addresses.currency,addresses.epoch,recipient);
  const cpi=buildNativePdaWorkConsentCpiV1(program,2n,payee,{payer:signer.address,currency:addresses.currency,
    epoch:addresses.epoch,recipient,receipt,systemProgram:address("11111111111111111111111111111111"),
    instructions:address("Sysvar1nstructions1111111111111111111111111")});
  const prefix=program.instruction.checkEpochAdvance({accounts:{currency:addresses.currency,latestEpoch:addresses.epoch,
    slotHashes:address("SysvarS1otHashes111111111111111111111111111")}});
  const blockhash=(await rpc.getLatestBlockhash().send()).value;
  const transaction=await signTransactionMessageWithSigners(appendTransactionMessageInstructions([prefix,controllerCall(cpi,[1])],
    setTransactionMessageLifetimeUsingBlockhash(blockhash,setTransactionMessageFeePayerSigner(signer,createTransactionMessage({version:0})))));
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction),{encoding:"base64"}).send();
  const afterConsent=broadcasts;
  const cases=[{...clientOptions,paidTip:{...clientOptions.paidTip!,amount:1n}},
    {...clientOptions,paidTip:{...clientOptions.paidTip!,payee:payee===null?address("11111111111111111111111111111111"):null}},
    {...clientOptions,paidTip:{...clientOptions.paidTip!,pdaAuthorization:{...pdaAuthorization!,controller:PROGRAM}}}];
  for(const [index,options] of cases.entries()) {
    const invalid=await NativeMiningClient.open({...options,signer:counted,directory:join(directory,`mismatched-prework-${index}`)});
    await assert.rejects(invalid.tick(),/pre-work consent domain\/terms differ/);
    assert.equal(await lstat(join(invalid.options.directory,"values")).then(()=>true,()=>false),false);
  }
  await request("testFinalizedBeforeWork",[true]);
  const provisional=await NativeMiningClient.open({...clientOptions,signer:counted,directory:join(directory,"provisional-prework")});
  await assert.rejects(provisional.tick(),/Finalized PDA pre-work consent is absent/);
  assert.equal(await lstat(join(provisional.options.directory,"values")).then(()=>true,()=>false),false);
  await request("testFinalizedBeforeWork",[false]);
  assert.equal(signs,0);assert.equal(broadcasts,afterConsent);
  console.error(JSON.stringify({pda_prework_client_refusals:{count:4,signatures:signs,broadcasts:broadcasts-afterConsent,workerStarted:false}}));
}
const client = coldMode ? { options: clientOptions, tick: async () => {
  const {epoch: omittedEpoch,directory: omittedDirectory,...unselected}=clientOptions;
  assert.equal(omittedEpoch,addresses.epoch);assert.equal(omittedDirectory,journeyDirectory);
  const next=await stepNativeMiningV1({...unselected,miningBudget,directory:join(directory,"cold-entry"),
    expectedGenesis:await rpc.getGenesisHash().send()});
  if(next.phase!=="mining")throw new Error("A selected journey cannot return to bootstrap");
  assert.equal(next.epoch,addresses.epoch);return next.state;
} } : await NativeMiningClient.open({
  rpc,
  boundaryRpcs: [
    { identity: "synthetic-local-observation-a", rpc },
    { identity: "synthetic-local-observation-b", rpc: otherRpc },
  ],
  signer,
  currency: addresses.currency,
  epoch: addresses.epoch,
  recipient,
  directory: journeyDirectory,
  minerExecutable: resolve("../perp_miner/build/perp-miner"),
  maximumPriorityMicroLamports: 0n,
  ...(miningBudgetMode ? {miningBudget} : {}),
  recoverRent: true,
  ...(atomicCleanup ? {cleanupMode:"atomic-direct-v1" as const} : {}),
  ...(aggregate?{aggregate:aggregatePlan}:{}),
  ...(paid?{paidTip:{amount:2n,payee,...(detachedConsent?{detachedConsent}:{}),...(pdaAuthorization?{pdaAuthorization}:{})}}:{}),
});
if (miningBudgetMode) {
  const oldCap = miningBudget.maximumFeeLamports;
  miningBudget.maximumFeeLamports = 1n;
  assert.equal(client.options.miningBudget?.maximumFeeLamports, oldCap, "caller mutation cannot rewrite budget approval");
  miningBudget.maximumFeeLamports = oldCap;
  if (phase === "verify-resume") {
    const original: Record<string, unknown> = JSON.parse(await readFile(join(journeyDirectory, checkpointFilename), "utf8"));
    assert.ok(original.pending, "real uncertain-submit wire must exist");
    assert.ok(original.miningReservationV1, "reservation is journaled with the real wire");
    const before = broadcasts;
    for (const label of ["missing", "wrong-action"]) {
      let signatures = 0;
      const counted = { ...signer, signTransactions: async (...args: Parameters<typeof signer.signTransactions>) => {
        signatures += 1; return signer.signTransactions(...args);
      } };
      const badDirectory = join(directory, `mining-budget-context-${label}`);
      await mkdir(badDirectory, { mode: 0o700 });
      const bad = { ...original };
      if (label === "missing") delete bad.miningReservationV1;
      else bad.miningReservationV1 = { version: 1, action: "commit", advance: false };
      await writeFile(join(badDirectory, checkpointFilename), JSON.stringify(bad), { mode: 0o600 });
      const invalid = await NativeMiningClient.open({ ...client.options, signer: counted, directory: badDirectory });
      await assert.rejects(invalid.tick(), /budget reservation differs/);
      const after: Record<string, unknown> = JSON.parse(await readFile(join(badDirectory, checkpointFilename), "utf8"));
      assert.deepEqual(after.pending, original.pending);
      assert.equal(signatures, 0);
      await assert.rejects(lstat(join(badDirectory, "values")), { code: "ENOENT" });
    }
    assert.equal(broadcasts, before);
    await assert.rejects(NativeMiningClient.open({ ...client.options,
      miningBudget: { ...miningBudget, maximumFeeLamports: oldCap - 1n } }), /binding differs/);
  }
}
if (aggregate && phase === "setup-commit") {
  const exposedPlan = client.options.aggregate;
  assert.ok(exposedPlan);
  // The original aggregatePlan remains the independent root oracle below.
  const exposedWord = exposedPlan.kind === "root"
    ? exposedPlan.siblings[0]
    : exposedPlan.commitments[0];
  assert.ok(exposedWord);
  exposedWord.fill(0xa5);
  console.error(JSON.stringify({ public_aggregate_plan_mutation: exposedPlan.kind }));
}
// SOURCE-ONLY candidate controls: not executed or typechecked in this phase.
if (phase === "cleanup-controls") {
  const saved = JSON.parse(await readFile(join(journeyDirectory,checkpointFilename),"utf8")) as {
    commitment:string; transcript:string;
  };
  const config = (await program.account.nativeCurrency.fetch(addresses.currency)).data;
  const verification = await pda("native-proof",new Uint8Array(bytes(addresses.currency)),
    new Uint8Array(bytes(addresses.epoch)),new Uint8Array(bytes(signer.address)),
    Uint8Array.from(Buffer.from(saved.transcript.replace(/^0x/,""),"hex")));
  const claim = await pda("native-claim",new Uint8Array(bytes(addresses.epoch)),new Uint8Array(bytes(recipient)));
  const commitment = await pda("native-commit",new Uint8Array(bytes(addresses.epoch)),
    Uint8Array.from(Buffer.from(saved.commitment.replace(/^0x/,""),"hex")));
  const latest = config.latestEpoch === 0n ? PROGRAM : await pda("native-epoch",
    new Uint8Array(bytes(addresses.currency)),new Uint8Array(getU64Encoder().encode(config.latestEpoch)));
  const check = program.instruction.checkEpochAdvance({accounts:{currency:addresses.currency,latestEpoch:latest,
    slotHashes:address("SysvarS1otHashes111111111111111111111111111")}});
  const originalClaim = (await program.account.nativeClaim.fetch(claim)).data;
  assert.equal(originalClaim.collected,1n);
  const otherWallet=(await request("testRecipientWallet")) as {bytes:Array<number>};
  const other=await createKeyPairSignerFromBytes(new Uint8Array(otherWallet.bytes));
  assert.notEqual(other.address,originalClaim.rentRecipient);
  const common={currency:addresses.currency,instructions:address("Sysvar1nstructions1111111111111111111111111")};
  const closeProgress=program.instruction.closeNativeProof({accounts:{...common,verification,refund:signer.address}});
  const wrongCloseClaim=program.instruction.closeNativeClaim({accounts:{...common,claim,refund:other.address}});
  const registered=(await program.account.nativeCommitment.fetch(commitment)).data;
  const closeCommitment=program.instruction.closeNativeCommitment({accounts:{...common,commitment,refund:registered.rentRecipient}});
  const blockhash=(await rpc.getLatestBlockhash().send()).value;
  const transaction=await signTransactionMessageWithSigners(appendTransactionMessageInstructions(
    [getSetComputeUnitLimitInstruction({units:1_400_000}),getSetComputeUnitPriceInstruction({microLamports:0n}),
      check,closeProgress,check,wrongCloseClaim,check,closeCommitment],
    setTransactionMessageLifetimeUsingBlockhash(blockhash,setTransactionMessageFeePayerSigner(signer,createTransactionMessage({version:0})))));
  const refusal=await request("testCleanupRollback",[getBase64EncodedWireTransaction(transaction)]);
  if(cleanupMode==="fallback")await writeFile(join(directory,"cleanup-refusal.json"),JSON.stringify(refusal),{mode:0o600});
  await request("testResult",[{phase,result:"real-wrong-refund-atomic-rollback"}]);
  input.close();process.stdin.unref();process.exit(0);
}
if(phase==="retire-prework") {
  const epoch=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
  await request("testWarp",[epoch.proofDeadline+1n]);
  const config=(await program.account.nativeCurrency.fetch(addresses.currency)).data;
  const numbered=(number:bigint)=>pda("native-epoch",new Uint8Array(bytes(addresses.currency)),new Uint8Array(getU64Encoder().encode(number)));
  const advance=program.instruction.advanceEpoch({accounts:{payer:signer.address,currency:addresses.currency,
    latestEpoch:config.latestEpoch===0n?PROGRAM:await numbered(config.latestEpoch),nextEpoch:await numbered(config.latestEpoch+1n),
    lastSeededEpoch:config.lastSeededEpoch===0n || config.lastSeededEpoch===config.latestEpoch?PROGRAM:await numbered(config.lastSeededEpoch),
    slotHashes:address("SysvarS1otHashes111111111111111111111111111"),miningProgram:PROGRAM,systemProgram:address("11111111111111111111111111111111")}});
  const receipt=await deriveNativePdaWorkConsentV1(PROGRAM,addresses.currency,addresses.epoch,recipient);
  const close=program.instruction.closeNativePdaWork({accounts:{currency:addresses.currency,receipt,refund:signer.address,
    instructions:address("Sysvar1nstructions1111111111111111111111111")}});
  const blockhash=(await rpc.getLatestBlockhash().send()).value;
  const transaction=await signTransactionMessageWithSigners(appendTransactionMessageInstructions([advance,close],
    setTransactionMessageLifetimeUsingBlockhash(blockhash,setTransactionMessageFeePayerSigner(signer,createTransactionMessage({version:0})))));
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction),{encoding:"base64"}).send();
  assert.equal((await program.account.nativePdaWorkConsent.fetchNullable(receipt)).exists,false);
  await request("testResult",[{phase,result:"expired-approval-retired-before-collection"}]);
  input.close();process.stdin.unref();process.exit(0);
}
async function observedMarker(name:string):Promise<unknown> {
  try{return JSON.parse(await readFile(join(directory,name,checkpointFilename),"utf8")).collected;}
  catch(error){
    if(error && typeof error==="object" && "code" in error && error.code==="ENOENT")return undefined;
    throw error instanceof Error?error:new Error(String(error));
  }
}
if(phase==="observed-route") {
  const before=broadcasts;
  const provisional=await NativeMiningClient.open({...client.options,directory:join(directory,"provisional-observed"),recoverRent:false});
  await request("testFinalizedBeforeCollection",[true,null]);
  assert.equal(await provisional.tick(),"pending");
  assert.equal(await observedMarker("provisional-observed"),undefined);
  await request("testFinalizedBeforeCollection",[false,null]);
  assert.equal(await provisional.tick(),"collected");
  const claim=await pda("native-claim",new Uint8Array(bytes(addresses.epoch)),new Uint8Array(bytes(recipient)));
  const terms=await deriveNativeTipV1(claim,PROGRAM);
  const unsettled=await NativeMiningClient.open({...client.options,directory:join(directory,"unsettled-observed"),recoverRent:false});
  await request("testFinalizedBeforeCollection",[true,terms]);
  await assert.rejects(unsettled.tick(),/Stored paid-tip route differs/);
  assert.equal(await observedMarker("unsettled-observed"),undefined);
  await request("testFinalizedBeforeCollection",[false,null]);
  assert.equal(await unsettled.tick(),"collected");
  assert.equal(broadcasts,before,"terminal observations must not sign/submit or clean up from provisional evidence");
  const wrong=await NativeMiningClient.open({...client.options,directory:join(directory,"wrong-observed-terms"),
    recoverRent:false,paidTip:{...client.options.paidTip!,amount:1n,...(detached?{detachedConsent:await signConsent(1n,payee)}:{})}});
  await assert.rejects(wrong.tick(),/Stored paid-tip route differs/);
  const fresh=await NativeMiningClient.open({...client.options,directory:join(directory,"correct-observed-terms"),recoverRent:false});
  assert.equal(await fresh.tick(),"collected");
  await request("testResult",[{phase,result:"exact-observed-terms"}]);
  input.close();process.stdin.unref();process.exit(0);
}
if(coldMode && phase === "selection-controls") {
  const selectionFile=join(directory,"cold-entry","active-epoch-v1.json");
  const selection=JSON.parse(await readFile(selectionFile,"utf8"));
  const journalPath=join(journeyDirectory,checkpointFilename);
  const journal=JSON.parse(await readFile(journalPath,"utf8"));
  assert.ok(journal.pending,"the old full-proof wire must remain unresolved");
  const latest=(await program.account.nativeCurrency.fetch(addresses.currency)).data;
  assert.ok(latest.latestEpoch>1n,"actual advancement discovered a newer epoch while old proof is pending");
  const {epoch: omittedEpoch,directory: omittedDirectory,...unselected}=clientOptions;
  assert.equal(omittedEpoch,addresses.epoch);assert.equal(omittedDirectory,journeyDirectory);
  const options={...unselected,miningBudget,directory:join(directory,"cold-entry"),expectedGenesis:await rpc.getGenesisHash().send()};
  const before=broadcasts;
  const override={...options,epoch:await pda("native-epoch",new Uint8Array(bytes(addresses.currency)),
    new Uint8Array(getU64Encoder().encode(latest.latestEpoch)))};
  await assert.rejects(stepNativeMiningV1(override),/cannot override its selected epoch/);
  assert.equal(broadcasts,before);
  assert.deepEqual(JSON.parse(await readFile(journalPath,"utf8")),journal);
  staleReadFence=BigInt(selection.minimumContextSlot);staleReadAddress=addresses.epoch;
  await assert.rejects(stepNativeMiningV1(options),/Minimum context slot/);
  assert.equal(staleReadFence,undefined);assert.equal(broadcasts,before);
  assert.deepEqual(JSON.parse(await readFile(journalPath,"utf8")),journal);
  const next=await stepNativeMiningV1(options);assert.equal(next.phase,"mining");
  if(next.phase!=="mining")assert.fail("old wire cannot be replaced by newer bootstrap");
  assert.equal(next.epoch,addresses.epoch);assert.equal(next.state,"submitted");
  assert.equal(broadcasts,before,"finalized old pending retires without another send or new-epoch work");
  assert.deepEqual(JSON.parse(await readFile(selectionFile,"utf8")).selected,selection.selected);
  await request("testResult",[{phase,result:{keptOldEpoch:true,pendingReconciled:true}}]);
  input.close();process.stdin.unref();process.exit(0);
}
if(phase === "boundary-retry") {
  // Signed bytes may land up to one blockhash lifetime after their simulation.
  // A finalized check/advance prefix refusal then changed nothing but the fee.
  const journal=async()=>JSON.parse(await readFile(join(journeyDirectory,checkpointFilename),"utf8")) as
    {pending?:{action:string;wireBase64:string};failure?:string;completedActions:Array<string>;minimumContextSlot?:string};
  const epochAddress=(number:bigint)=>pda("native-epoch",new Uint8Array(bytes(addresses.currency)),
    new Uint8Array(getU64Encoder().encode(number)));
  const latestEpoch=async()=>(await program.account.nativeCurrency.fetch(addresses.currency)).data.latestEpoch;
  const own=(await program.account.nativeEpoch.fetch(addresses.epoch)).data;
  assert.equal(await latestEpoch(),2n,"the upload boundary already advanced to the second epoch");
  const second=(await program.account.nativeEpoch.fetch(await epochAddress(2n))).data;
  assert.ok(second.commitDeadline<own.proofDeadline,"the journey's proof window spans the next boundary");
  const completed=(await journal()).completedActions;
  const landRetried=async(code:number,prefix:"checkEpochAdvance"|"advanceEpoch")=>{
    const before=await journal();assert.ok(before.pending,"the signed wire is in flight");
    const message=getCompiledTransactionMessageDecoder().decode(getTransactionDecoder().decode(
      getBase64Encoder().encode(before.pending.wireBase64)).messageBytes);
    assert.ok(message.version===0);
    assert.deepEqual(Array.from(message.instructions[2].data??[]),
      program.idl.instructions.find(instruction=>instruction.name===prefix)?.discriminator,`${prefix} prefix is in flight`);
    assert.deepEqual(await request("testLandHeld"),{InstructionError:[2,{Custom:code}]},
      "the held wire fails atomically at its epoch prefix");
    await client.tick();
    const after=await journal();
    assert.equal(after.failure,undefined,"a stale epoch prefix is not a terminal journey failure");
    assert.equal(after.pending,undefined,"the failed signature cannot land again");
    assert.deepEqual(after.completedActions,completed,"the failed action is not completed");
    assert.ok(BigInt(after.minimumContextSlot??"0")>=BigInt(before.minimumContextSlot??"0"));
  };
  // EpochAdvanceRequired: the latest commit deadline passes while the check is in flight.
  await request("testHoldNextSend");
  assert.equal(await client.tick(),"pending");
  await request("testWarp",[second.commitDeadline]);
  await landRetried(6017,"checkEpochAdvance");
  // WrongDomain: a competing caller starts the third epoch before the held advancement.
  await request("testHoldNextSend");
  assert.equal(await client.tick(),"pending");
  await submit(program.instruction.startEpoch(3n,{accounts:{payer:signer.address,currency:addresses.currency,
    epoch:await epochAddress(3n),previousEpoch:await epochAddress(2n),lastSeededEpoch:addresses.epoch,
    slotHashes:address("SysvarS1otHashes111111111111111111111111111"),systemProgram:address("11111111111111111111111111111111")}}));
  assert.equal(await latestEpoch(),3n);
  await landRetried(6007,"advanceEpoch");
  // The next tick rereads the competitor's epoch and completes the same action once.
  for(let ticks=0;ticks<4 && (await journal()).completedActions.length===completed.length;ticks++)await client.tick();
  const resumed=await journal();
  assert.equal(resumed.completedActions.length,completed.length+1);
  assert.equal(resumed.failure,undefined);assert.equal(resumed.pending,undefined);
  assert.equal(await latestEpoch(),3n,"the retry checks the competitor's epoch without starting another");
  await request("testResult",[{phase,result:{retried:[6017,6007],action:resumed.completedActions.at(-1)}}]);
  input.close();process.stdin.unref();process.exit(0);
}
// The verifier transactions this journey's actual proof needs: the planner's schedule for the
// uploaded payload's ℓ and r = 2^T mod ℓ, in the mode the client runs (batched by default;
// legacy is the program's 56 default steps).
async function plannedAdvances(): Promise<number> {
  const saved=JSON.parse(await readFile(join(journeyDirectory,checkpointFilename),"utf8")) as {proofData?:string};
  assert.ok(saved.proofData,"the journal holds the uploaded proof payload");
  const data=Buffer.from(saved.proofData,"hex");
  const ell=leBigInt(data.subarray(PRIME_RANGE[0],PRIME_RANGE[1]));
  let residual=1n;
  for(let base=2n%ell,exponent=data.readBigUInt64LE(PRIME_RANGE[1]);exponent>0n;exponent>>=1n,base=base*base%ell)
    if((exponent&1n)===1n)residual=residual*base%ell;
  return planAdvance(ell,residual,advanceModeFromEnv()).length;
}
const planned = phase === "verify-resume" || phase === "collect" || phase === "closed-restart" ? await plannedAdvances() : undefined;
let final = "";
if (phase === "upload") {
  const epoch = (await program.account.nativeEpoch.fetch(addresses.epoch)).data;
  await request("testWarp", [epoch.commitDeadline]);
}
if (phase.startsWith("uncertain-")) {
  if(phase==="uncertain-cleanup" && cleanupMode==="fallback")
    refusedCleanupSimulation=JSON.parse(await readFile(join(directory,"cleanup-refusal.json"),"utf8"));
  if(aggregate && phase==="uncertain-collect") {
    const destination=(await getProgramDerivedAddress({programAddress:address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"),seeds:[bytes(recipient),bytes(tokenProgram),bytes(addresses.mint)]}))[0];
    assert.equal((await rpc.getAccountInfo(destination,{encoding:"base64"}).send()).value,null,"root collection must actually create its ATA atomically");
  }
  await request("testDropNextSendResponse");
}
if (phase === "verify-resume") {
  const saved = JSON.parse(
    await readFile(join(journeyDirectory, checkpointFilename), "utf8"),
  ) as { minimumContextSlot?: string };
  assert.ok(BigInt(saved.minimumContextSlot ?? "0") > 0n);
  staleReadFence = BigInt(saved.minimumContextSlot!);
  if (coldMode) staleReadAddress = addresses.epoch;
  const before = broadcasts;
  await assert.rejects(client.tick(), /Minimum context slot/);
  assert.equal(staleReadFence, undefined);
  assert.equal(
    broadcasts,
    before,
    "lagging state cannot trigger another signed append",
  );
}
if (phase === "collect" || phase === "uncertain-collect" || phase === "collect-only") {
  const epoch = (await program.account.nativeEpoch.fetch(addresses.epoch)).data;
  await request("testWarp", [epoch.proofDeadline+(pdaMode?1n:0n)]);
}
if (miningBudgetMode && phase === (atomicCleanup ? "collect-only" : (paid || aggregate) ? "uncertain-collect" : "collect")) {
  let signatures = 0;
  const counted = { ...signer, signTransactions: async (...args: Parameters<typeof signer.signTransactions>) => {
    signatures += 1; return signer.signTransactions(...args);
  } };
  const before = broadcasts, badDirectory = join(directory, "mining-budget-fee");
  const invalid = await NativeMiningClient.open({ ...client.options, signer: counted,
    directory: badDirectory, miningBudget: { ...miningBudget, maximumFeeLamports: 1n }, recoverRent: false });
  // A real admitted claim exists; the exact simulated collection message can be
  // fee-quoted here without computing another proof or signing a transaction.
  await assert.rejects(invalid.tick(), /fee exceeds caller cap/);
  assert.equal(signatures, 0); assert.equal(broadcasts, before);
  await assert.rejects(lstat(join(badDirectory, "values")), { code: "ENOENT" });
}
for (let ticks = 0; ticks < 400; ticks++) {
  final = await client.tick();
  if (phase === "expired-new-worker") {
    assert.equal(final, "expired");
    break;
  }
  const checkpoint = JSON.parse(
    await readFile(join(directory,...(coldMode?["cold-entry","mining"]:["journey"]),checkpointFilename), "utf8"),
  ) as { completedActions: Array<string> };
  if (phase === "setup-commit" && final === "committed") break;
  if (phase === "upload" && checkpoint.completedActions.includes("upload:256"))
    break;
  if (phase === "collect-only" && checkpoint.completedActions.includes("collect")) break;
  if((paid || aggregate) && phase==="verify-resume" && checkpoint.completedActions.filter(action=>action.startsWith("advance:")).length===planned)break;
  if(aggregate && phase==="membership-resume") {
    const state=JSON.parse(await readFile(join(journeyDirectory,checkpointFilename),"utf8"));
    const prepared=prepareNativeAggregateV1(aggregatePlan,Uint8Array.from(Buffer.from(state.commitment.replace(/^0x/,""),"hex")));
    const finalOffset=prepared.siblings.length===0?"root-path-begin":`root-path:${Math.floor((prepared.siblings.length-1)/8)*8}`;
    if(checkpoint.completedActions.includes(finalOffset))break;
  }
  if ((phase === "verify-resume" || phase === "admit-resume") && final === "waiting-finality") break;
  if ((phase === "collect" || phase === "closed-restart") && final === "closed")
    break;
  if (ticks === 399)
    throw new Error(`Client did not finish phase ${phase}: ${final}`);
}
if (phase === "setup-commit") {
  assert.equal(final, "committed");
  if(aggregate){
    const rootPlan=(client.options as typeof client.options & {aggregate?:unknown}).aggregate;
    assert.ok(rootPlan,"finite root worker must retain an explicit kind1 aggregate journey");
    const saved=JSON.parse(await readFile(join(journeyDirectory,checkpointFilename),"utf8"));
    const direct=await pda("native-commit",new Uint8Array(bytes(addresses.epoch)),Uint8Array.from(Buffer.from(saved.commitment.replace(/^0x/,""),"hex")));
    assert.equal((await program.account.nativeCommitment.fetchNullable(direct)).exists,false,"aggregate worker must not masquerade as direct commitment");
    const prepared=prepareNativeAggregateV1(aggregatePlan,Uint8Array.from(Buffer.from(saved.commitment.replace(/^0x/,""),"hex")));
    const root=await deriveNativeRootV1(PROGRAM,addresses.epoch,prepared.value);
    const recorded=(await program.account.nativeRoot.fetch(root)).data;
    assert.equal(recorded.registered,1n);assert.deepEqual(Array.from(recorded.value),Array.from(prepared.value));
    await assert.rejects(NativeMiningClient.open({...client.options,aggregate:{kind:"root",position:0n,siblings:[new Uint8Array(32)]}}),/binding differs/);

  }
  if(paid){
    for(const paidTip of [
      {...client.options.paidTip!,amount:1n,...(detached?{detachedConsent:await signConsent(1n,payee)}:{})},
      {...client.options.paidTip!,payee:payee===null?address("11111111111111111111111111111111"):null,...(detached?{detachedConsent:await signConsent(2n,null)}:{})}]) {
      await assert.rejects(NativeMiningClient.open({...client.options,paidTip}),/binding differs/);
    }
  }
}
if (phase === "verify-resume" && !paid && !aggregate || phase === "admit-resume") assert.equal(final, "waiting-finality");
if (phase === "collect" || phase === "closed-restart") {
  assert.equal(final, "closed");
  const currency = (
    await program.account.nativeCurrency.fetch(addresses.currency)
  ).data;
  assert.equal(currency.minedTotal, 5n);
  const epoch = (await program.account.nativeEpoch.fetch(addresses.epoch)).data;
  assert.equal(epoch.count, 1n);
  assert.equal(epoch.collectedCount, 1n);
  const mint = (await fetchMint(rpc, addresses.mint)).data;
  assert.equal(mint.supply, 5n);
  const gate = (await program.account.nativeSupply.fetch(currency.supply)).data;
  assert.equal(gate.currency, addresses.currency);
  assert.equal(gate.mint, addresses.mint);
  assert.equal(gate.minedTotal, currency.minedTotal);
  const destination = (
    await getProgramDerivedAddress({
      programAddress: address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"),
      seeds: [
        bytes(recipient),
        bytes(tokenProgram),
        bytes(addresses.mint),
      ],
    })
  )[0];
  const tokens = (await fetchToken(rpc, destination)).data;
  assert.equal(tokens.amount, paid && payee!==null?3n:5n);
  if(paid && payee!==null){
    const payeeAta=(await getProgramDerivedAddress({programAddress:address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"),
      seeds:[bytes(payee),bytes(tokenProgram),bytes(addresses.mint)]}))[0];
    const paidTokens=(await fetchToken(rpc,payeeAta)).data;
    assert.equal(paidTokens.amount,2n);assert.equal(paidTokens.owner,payee);assert.equal(paidTokens.mint,addresses.mint);
  }
  assert.equal(tokens.owner, recipient);
  assert.equal(tokens.mint, addresses.mint);
  const checkpoint = JSON.parse(
    await readFile(join(directory,...(coldMode?["cold-entry","mining"]:["journey"]),checkpointFilename), "utf8"),
  ) as { completedActions: Array<string> };
  for (const action of [
    "commit",
    "begin",
    "admit",
    "collect",
    ...(cleanupMode === "atomic" || cleanupMode === "budget-atomic" || coldMode ? ["close-direct-v1"] : ["close-progress","close-claim",
      ...(aggregate?["close-root-path","close-root"]:["close-commitment"])]),
  ])
    assert.equal(
      checkpoint.completedActions.filter((a) => a === action).length,
      1,
    );
  assert.equal(
    checkpoint.completedActions.filter((a) => a.startsWith("advance:")).length,
    planned,
  );
  const extra=aggregate?2+Math.ceil((aggregatePlan.kind==="root"?aggregatePlan.siblings.length:Math.ceil(Math.log2(aggregatePlan.commitments.length)))/8):0;
  // Direct PDA fixtures retire approval outside the worker. Aggregate fixtures
  // leave it live, so the worker must journal its one rent-refund transaction.
  const workerPreworkClose = aggregate && pdaMode ? 1 : 0;
  assert.equal(checkpoint.completedActions.filter(action=>action==="close-prework").length, workerPreworkClose);
  // Commit, begin, five uploads, admit, collect and three closes (and close-tip when paid),
  // around the planned verifier steps.
  assert.equal(checkpoint.completedActions.length, (paid?13:12)+planned!+extra+workerPreworkClose-(cleanupMode==="atomic" || cleanupMode==="budget-atomic" || coldMode?2:0));
  if(cleanupMode === "atomic" || cleanupMode === "budget-atomic" || coldMode) {
    for(const action of ["close-progress","close-claim","close-commitment"])
      assert.equal(checkpoint.completedActions.includes(action),false,"one bundle is journaled without inventing per-item transactions");
  }
  if(paid)assert.equal(checkpoint.completedActions.filter(action=>action==="close-tip").length,1);
}
if (phase === "expired-new-worker") {
  assert.equal((await fetchMint(rpc, addresses.mint)).data.supply, 5n);
}
await request("testResult", [{ phase, result: final, ...(planned === undefined ? {} : { plannedAdvances: planned }) }]);
input.close();
process.stdin.unref();

}

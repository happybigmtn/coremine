// The Rust integration test owns the SVM and synthetic signer. This IPC adapter
// transports Kit JSON-RPC payloads to actual transaction execution, without a server.
import assert from "node:assert/strict";
import { createInterface } from "node:readline";
import { readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import {
  address,
  createSolanaRpcFromTransport,
  createKeyPairSignerFromBytes,
  getProgramDerivedAddress,
  getAddressEncoder,
  getU64Encoder,
  getBase64EncodedWireTransaction,
  createTransactionMessage,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  appendTransactionMessageInstructions,
  addSignersToTransactionMessage,
  signTransactionMessageWithSigners,
  type RpcTransport,
  type Address,
  type Instruction,
  type KeyPairSigner,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import { fetchMint, fetchToken } from "@solana-program/token";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { deriveNativeMintV2 } from "../client/mint-v2.js";
import { PROGRAM, TOKEN_GATE } from "../client/native-client.js";
import { NativeAirdropClientV3, airdropCheckpointBindingV3, decodeAirdropCheckpointV3, type AirdropCheckpointV3 } from "../client/airdrop-client.js";
import { prepareNativeAirdropProofV3, deriveNativeAirdropV3, airdropLeafV3, airdropRootV3,
  deriveNativeAirdropClaimV3, buildBeginAirdropProofV3, buildCloseAirdropProofV3, buildFinalizeAirdropProofInstructionsV3 } from "../client/airdrop-v3.js";
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { DurableTransactions } from "../client/transactions.js";
import { CheckpointFile, CheckpointStore } from "../client/checkpoint.js";

const pending = new Map<string, (value: unknown) => void>();
let staleReadFence: bigint | undefined;
let broadcasts = 0;
let staleRefusals = 0;
let receiptFinalizedSlot: bigint | undefined;
let withholdCleanup = false;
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
    throw new Error("IPC test RPC error");
  }
  return response.result;
}
const transport: RpcTransport = async <TResponse>({
  payload,
}: Parameters<RpcTransport>[0]): Promise<TResponse> => {
  const p = payload as { method: string; params: Array<unknown>; id: string };
  if (p.method === "sendTransaction") {
    broadcasts += 1;
    if (withholdCleanup) throw new Error("controlled historical cleanup send timeout before bank admission");
    if (phase === "external-final") {
      const saved=JSON.parse(await readFile(join(directory,"external-journal","airdrop-v3.json"),"utf8")) as {minimumContextSlot:string};
      assert.ok(receiptFinalizedSlot !== undefined);
      assert.ok(BigInt(saved.minimumContextSlot) >= receiptFinalizedSlot,
        "finalized receipt context must be durable before cleanup is signed/broadcast");
    }
  }
  if (p.method === "getAccountInfo" && staleReadFence !== undefined) {
    const config = p.params[1] as { minContextSlot?: bigint };
    assert.ok(
      BigInt(config.minContextSlot ?? 0) >= staleReadFence,
      "restarted worker must fence lagging pool account reads",
    );
    staleReadFence = undefined;
    staleRefusals += 1;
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
  const result = await request(p.method, p.params);
  if (phase === "external-final" && p.method === "getAccountInfo" && p.params[0] === claim) {
    const config=p.params[1] as {commitment?:string};
    const account=result as {context:{slot:number};value:unknown};
    if((config.commitment ?? "finalized") === "finalized" && account.value !== null) receiptFinalizedSlot=BigInt(account.context.slot);
  }
  if (phase === "resume" && p.method === "getSignatureStatuses") {
    const statuses = result as { value: Array<{ slot: number; confirmationStatus: string } | null> };
    if (statuses.value[0]?.confirmationStatus === "finalized") staleReadFence = BigInt(statuses.value[0].slot);
  }
  return { jsonrpc: "2.0", id: p.id, result } as TResponse;
};
const rpc = createSolanaRpcFromTransport(transport);
const otherRpc = createSolanaRpcFromTransport(async (config) =>
  transport(config),
);
const phase = process.argv[2],
  directory = process.argv[3];
const tokenProgram = address(process.argv[4]);
const wallet = (await request("testWallet")) as { bytes: Array<number> };
const signer = await createKeyPairSignerFromBytes(new Uint8Array(wallet.bytes));
const program = new Program<Solana>(idl, { rpc });
const bytes = (a: Address) => getAddressEncoder().encode(a);
const pda = async (label: string, ...seeds: Array<Uint8Array>) =>
  (
    await getProgramDerivedAddress({
      programAddress: PROGRAM,
      seeds: [new TextEncoder().encode(label), ...seeds],
    })
  )[0];

const gate = new Program<CoremineTokenGate>(gateIdl, { rpc });
const SYSTEM = address("11111111111111111111111111111111");
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const currency = await pda("native-currency", new Uint8Array(bytes(signer.address)), new Uint8Array(32).fill(45));
const mint = await deriveNativeMintV2(currency, new Uint8Array(32).fill(7), TOKEN_GATE);
const airdrop = await deriveNativeAirdropV3(currency, TOKEN_GATE);
// Exercise actual non-wallet recipients through standard atomic ATA+claim.
const recipient = tokenProgram === address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA") ? SYSTEM : airdrop;
const domain = { genesis: new Uint8Array(32).fill(7), miningProgram: PROGRAM,
  tokenGateProgram: TOKEN_GATE, currency, mint, decimals: 6 };
const amount = 17n, position = 0xdeadbeefn;
const path = Array.from({length:32},(_,i)=>new Uint8Array(32).fill(i+1));
const root = airdropRootV3(airdropLeafV3(domain, recipient, amount), position, path);
const plan = await prepareNativeAirdropProofV3(domain, root, airdrop, signer.address, recipient, amount, position, path);
const supply = (await getProgramDerivedAddress({programAddress:TOKEN_GATE,
  seeds:[new TextEncoder().encode("native-supply"),bytes(currency)]}))[0];
const destination=(await getProgramDerivedAddress({programAddress:ASSOCIATED,
  seeds:[bytes(recipient),bytes(tokenProgram),bytes(mint)]}))[0];
const claim = await deriveNativeAirdropClaimV3(airdrop, recipient, TOKEN_GATE);
async function submit(instruction:Instruction) {
  const blockhash=(await rpc.getLatestBlockhash().send()).value;
  const message=appendTransactionMessageInstructions([instruction],setTransactionMessageLifetimeUsingBlockhash(blockhash,
    setTransactionMessageFeePayerSigner(signer,createTransactionMessage({version:0}))));
  const transaction=await signTransactionMessageWithSigners(message);
  await rpc.sendTransaction(getBase64EncodedWireTransaction(transaction),{encoding:"base64"}).send();
}
if(phase === "setup") {
  const vector=JSON.parse(await readFile(resolve("../docs/specs/perp-mining-vectors/vectors.json"),"utf8")) as {modulus:{N:string}};
  const name=new Array<number>(64).fill(0), symbol=new Array<number>(16).fill(0);
  name.splice(0,7,...new TextEncoder().encode("Airdrop"));symbol.splice(0,3,...new TextEncoder().encode("AIR"));
  // Created at the scenario's own clock: create_currency anchors a past earliest start at its clock (G-1).
  await request("testWarp",[99]);
  await submit(program.instruction.createCurrencyV3({identity:new Array<number>(32).fill(45),genesis:Array.from(domain.genesis),
    name,symbol,modulus:Array.from(Buffer.from(vector.modulus.N.replace(/^0x/,""),"hex")),decimals:6,
    epochBudget:5n,eraLength:2n,squarings:1000n,workWindow:10n,proofWindow:14n,earliestStart:100n,airdropCeiling:17n},
    Array.from(root),{accounts:{payer:signer.address,currency,mint,supply,airdrop,tokenGateProgram:TOKEN_GATE,
      tokenProgram,systemProgram:SYSTEM,miningProgram:PROGRAM}}));
  await request("testWarp",[99]);
} else {
  if (phase === "external-final") await request("testFinalizeCurrent");
  const clientDirectory = ["external-receipt", "external-final", "external-era"].includes(phase)
    ? join(directory, "external-journal") : directory;
  const options={rpc,signer,plan,tokenProgram,directory:clientDirectory,maximumPriorityMicroLamports:0n};
  const client=await NativeAirdropClientV3.open(options);
  try {
    if(phase === "begin") {
      const first=client.tick();
      await assert.rejects(client.tick(),/already active/);
      await assert.rejects(client.close(),/active airdrop step/);
      assert.equal(await first,"waiting-start");
      assert.equal(broadcasts,0);
      await request("testWarp",[100]);
      assert.equal(await client.tick(),"submitted");
      assert.equal((await gate.account.nativeAirdropProofV3.fetch(plan.proof)).data.processed,0);
    } else if(phase === "upload") {
      await client.tick();await client.tick();
      assert.equal((await gate.account.nativeAirdropProofV3.fetch(plan.proof)).data.processed,16);
    } else if(phase === "uncertain-upload" || phase === "uncertain-claim") {
      const saved=JSON.parse(await readFile(join(directory,"airdrop-v3.json"),"utf8")) as {pending?:unknown};
      assert.ok(saved.pending,"the previous process left a journaled transaction");
      await request("testDropNextSendResponse");
      if (phase === "uncertain-upload") await client.tick();
      else {
        // Another actual signer sponsors the permissionless atomic issuance.
        // The proof authority/fresh client has no pending claim signature.
        const wallet=await request("testSponsorWallet") as {bytes:Array<number>};
        const sponsor=await createKeyPairSignerFromBytes(Uint8Array.from(wallet.bytes));
        const data=(await gate.account.nativeAirdropProofV3.fetch(plan.proof)).data;
        const proofCursor={...data,genesis:Uint8Array.from(data.genesis),root:Uint8Array.from(data.root),
          node:Uint8Array.from(data.node),transcript:Uint8Array.from(data.transcript)};
        const instructions=buildFinalizeAirdropProofInstructionsV3(program,sponsor,plan,proofCursor,
          {payer:sponsor.address,currency,supply,airdrop,proof:plan.proof,claim,mint,recipient,destination,
            tokenGateProgram:TOKEN_GATE,tokenProgram,associatedTokenProgram:ASSOCIATED,systemProgram:SYSTEM});
        const store=new CheckpointStore(join(directory,"sponsor"));
        const release=await store.lock();
        try { const state=await store.load("synthetic-permissionless-claim");
          await new DurableTransactions(rpc,sponsor,store,state,0n).submitInstructions("sponsor-claim",instructions);
        } finally {await release();}
      }
      assert.fail("committed-response loss must kill the Node process");
    } else if(phase === "resume") {
      await assert.rejects(client.tick(),/Minimum context slot/);
      assert.equal(staleRefusals,1);
      const saved=JSON.parse(await readFile(join(directory,"airdrop-v3.json"),"utf8")) as {minimumContextSlot:string};
      assert.ok(BigInt(saved.minimumContextSlot)>0n);
      assert.equal(await client.tick(),"submitted");
      assert.equal((await gate.account.nativeAirdropProofV3.fetch(plan.proof)).data.processed,32);
    } else if (phase === "external-receipt") {
      assert.equal(await client.tick(), "waiting-finality");
      assert.equal(broadcasts,0,"confirmed receipt must not close proof or acknowledge completion");
      assert.equal((await gate.account.nativeAirdropProofV3.fetchNullable(plan.proof)).exists,true);
      await client.close();
      const store=new CheckpointFile<AirdropCheckpointV3>(clientDirectory,{
        filename:"airdrop-v3.json",decode:decodeAirdropCheckpointV3,
        initial:(binding)=>({kind:"airdrop-v3",version:1,binding,completedActions:[]})});
      const release=await store.lock();
      try {
        const state=await store.load(airdropCheckpointBindingV3(plan,tokenProgram,signer.address));
        state.completedActions=["close-proof"];state.collected=true;
        withholdCleanup=true;
        try { await new DurableTransactions(rpc,signer,store,state,0n).submit("close-proof",buildCloseAirdropProofV3(gate,plan)); }
        finally { withholdCleanup=false; }
        assert.ok(state.pending,"actual simulated/signed old cleanup is durable but its bank outcome is unknown");
      } finally {await release();}
      const before=broadcasts;
      const restarted=await NativeAirdropClientV3.open(options);
      try { assert.equal(await restarted.tick(),"waiting-finality"); }
      finally {await restarted.close();}
      assert.equal(broadcasts,before,"old saved cleanup/complete marker must not rebroadcast without finalized receipt");
      assert.equal((await gate.account.nativeAirdropProofV3.fetchNullable(plan.proof)).exists,true);
    } else if (phase === "external-final") {
      assert.equal(await client.tick(),"pending");
      assert.equal(await client.tick(),"complete");
      assert.equal(broadcasts,1,"only finalized receipt permits rent recovery");
      const saved=JSON.parse(await readFile(join(clientDirectory,"airdrop-v3.json"),"utf8")) as {minimumContextSlot:string};
      assert.ok(BigInt(saved.minimumContextSlot)>0n);
    } else if (phase === "external-era") {
      await request("testFinalizedSnapshot");
      let previous=PROGRAM;
      for (let number=1n;number<=3n;number++) {
        await request("testWarp",[100n+(number-1n)*10n]);
        const epoch=await pda("native-epoch",new Uint8Array(bytes(currency)),new Uint8Array(getU64Encoder().encode(number)));
        await submit(program.instruction.startEpoch(number,{accounts:{payer:signer.address,currency,epoch,
          previousEpoch:previous,lastSeededEpoch:previous,
          slotHashes:address("SysvarS1otHashes111111111111111111111111111"),systemProgram:SYSTEM}}));
        await request("testWarp",[101n+(number-1n)*10n]);
        await submit(program.instruction.fixSeed({accounts:{currency,epoch,
          slotHashes:address("SysvarS1otHashes111111111111111111111111111")}}));
        previous=epoch;
      }
      assert.equal((await program.account.nativeCurrency.fetch(currency)).data.seededCount,3n);
      await request("testFinalizeCurrent");
      // r3: an allocation never expires; a claim begun after the first era completes.
      let state="";
      for (let round=0;round<40&&state!=="complete";round++) {
        state=await client.tick();
        assert.notEqual(state,"expired");
        if (state==="submitted"||state==="waiting-finality"||state==="pending") await request("testFinalizeCurrent");
      }
      assert.equal(state,"complete");
    } else if(phase === "claim-resume") {
      // The lost ATA+claim response must reconcile to the same receipt, never mint again.
      assert.equal(await client.tick(),"complete");
      assert.equal(broadcasts,0,"external finalized cleanup already closed proof after the lost claim");
    } else if(phase === "closed-restart") {
      assert.equal(await client.tick(),"complete");assert.equal(broadcasts,0);
      const other=await NativeAirdropClientV3.open({...options,directory:join(directory,"fresh-journal")});
      try {assert.equal(await other.tick(),"complete");} finally {await other.close();}
      assert.equal(broadcasts,0,"a fresh checkpoint cannot reopen the receipt");
      await assert.rejects(NativeAirdropClientV3.open({...options,plan:{...plan,domain:{...domain,decimals:5}}}));
      await assert.rejects(NativeAirdropClientV3.open({...options,plan:{...plan,recipient:signer.address}}));
      await assert.rejects(NativeAirdropClientV3.open({...options,tokenProgram:PROGRAM}));
    } else if(phase === "recreated-proof") {
      // Recreating temporary storage is allowed, but the client must only close it.
      await submit(buildBeginAirdropProofV3(gate,plan));
      assert.equal(await client.tick(),"submitted");
      assert.equal(await client.tick(),"complete");
      assert.equal(broadcasts,2,"one recreated begin and one close; no mint/append");
    } else assert.fail(`unknown phase ${phase}`);
  } finally {await client.close();}
  await assert.rejects(client.tick(),/client is closed/);
  if (phase === "closed-restart") {
    const otherRecipient = await prepareNativeAirdropProofV3(domain,
      airdropRootV3(airdropLeafV3(domain, signer.address, amount), position, path),
      airdrop, signer.address, signer.address, amount, position, path);
    await assert.rejects(NativeAirdropClientV3.open({...options,plan:otherRecipient}), /binding differs/);
    await assert.rejects(NativeAirdropClientV3.open({...options,tokenProgram:
      tokenProgram === address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")
        ? address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb")
        : address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")}), /binding differs/);
    const differentRoot=await prepareNativeAirdropProofV3(domain,
      airdropRootV3(airdropLeafV3(domain,recipient,amount+1n),position,path),
      airdrop,signer.address,recipient,amount+1n,position,path);
    await assert.rejects(NativeAirdropClientV3.open({...options,plan:differentRoot}), /binding differs/);
    // A fresh local file still cannot substitute an onchain immutable root.
    await assert.rejects(NativeAirdropClientV3.open({...options,plan:differentRoot,
      directory:join(directory,"wrong-root")}), /configuration differs/);
  }
  if(["claim-resume","closed-restart","recreated-proof"].includes(phase)) {
    const a=(await gate.account.nativeAirdropV3.fetch(airdrop)).data;
    const s=(await gate.account.nativeSupply.fetch(supply)).data;
    const m=(await fetchMint(rpc,mint)).data;
    const t=(await fetchToken(rpc,destination)).data;
    const r=(await gate.account.nativeAirdropClaimV3.fetch(claim)).data;
    assert.equal(a.airdroppedTotal,17n);assert.equal(s.minedTotal,0n);
    assert.equal(m.supply,17n);assert.equal(t.amount,17n);assert.equal(t.owner,recipient);
    assert.equal(r.amount,17n);assert.equal(r.claimed,1);
    assert.equal((await gate.account.nativeAirdropProofV3.fetchNullable(plan.proof)).exists,false);
  }
}
await request("testResult",[{phase}]);
input.close();

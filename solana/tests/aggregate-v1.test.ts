import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import { copyNativeAggregatePlanV1, prepareNativeAggregateV1 } from "../client/aggregate-v1.js";
const raw=(hex:string)=>Uint8Array.from(Buffer.from(hex.replace(/^0x/,""),"hex"));
test("published aggregate reproduces original ordered reference and retains duplicate positions",async()=>{
  const vectors=JSON.parse(await readFile(new URL("../../docs/specs/perp-mining-vectors/vectors.json",import.meta.url),"utf8"));
  const commitments:Array<Uint8Array>=vectors.trees.commitments.map(raw);
  for(let position=0;position<commitments.length;position++){
    const plan=copyNativeAggregatePlanV1({kind:"leaves",position:BigInt(position),commitments:commitments.map((value,index)=>index===position?null:value)});
    const prepared=prepareNativeAggregateV1(plan,commitments[position]);
    assert.deepEqual(prepared.value,raw(vectors.trees.built_by_position.root));
    const proof=vectors.trees.built_by_position.proofs.find((entry:{position:number})=>entry.position===position);
    assert.deepEqual(prepared.siblings,proof.path.map(raw));
  }
});
test("aggregate plan rejects missing, repeated or misplaced local leaves and copies caller bytes",()=>{
  const word=new Uint8Array(32).fill(4);
  for(const commitments of [[],[word],[null,null],[null,word]])assert.throws(()=>copyNativeAggregatePlanV1({kind:"leaves",position:1n,commitments}));
  assert.throws(()=>copyNativeAggregatePlanV1({kind:"root",position:1n<<24n,siblings:Array.from({length:24},()=>word)}));
  const plan=copyNativeAggregatePlanV1({kind:"root",position:0n,siblings:[word]});
  const before=prepareNativeAggregateV1(plan,new Uint8Array(32));word.fill(99);
  assert.deepEqual(prepareNativeAggregateV1(plan,new Uint8Array(32)),before);
});

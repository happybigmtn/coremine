import assert from "node:assert/strict";
import test from "node:test";
import {readFile}from"node:fs/promises";
import {publishedCommitmentRootV1,commitmentRootFromPathV1}from"../client/root-v1.js";
const raw=(s:string)=>Uint8Array.from(Buffer.from(s.replace(/^0x/,""),"hex"));
test("ordered trees preserve published reference roots and position-described size ordering",async()=>{
 const vectors=JSON.parse(await readFile(new URL("../../docs/specs/perp-mining-vectors/vectors.json",import.meta.url),"utf8"));
 for(const kind of["built_by_position","built_by_size"]){const tree=vectors.trees[kind];for(const p of tree.proofs){assert.deepEqual(commitmentRootFromPathV1(raw(p.commitment),BigInt(p.position),p.path.map(raw)),raw(tree.root));}}
 assert.deepEqual(publishedCommitmentRootV1(vectors.trees.commitments.map(raw)),raw(vectors.trees.built_by_position.root));
});
test("full24level position domain remains; oversized positions and paths refuse",()=>{
 const c=new Uint8Array(32).fill(3),path=Array.from({length:24},()=>new Uint8Array(32).fill(7));
 assert.equal(commitmentRootFromPathV1(c,(1n<<24n)-1n,path).length,32);
 assert.throws(()=>commitmentRootFromPathV1(c,1n<<24n,path),/position/);
 assert.throws(()=>commitmentRootFromPathV1(c,0n,[...path,c]),/depth/);
 assert.throws(()=>publishedCommitmentRootV1([]),/count/);
 assert.throws(()=>publishedCommitmentRootV1(Array.from({length:17},()=>c)),/count/);
});

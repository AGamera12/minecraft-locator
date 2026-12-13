import test from "node:test";
import assert from "node:assert/strict";
import { tileAt, tileCount, BORDER, scanBorder, mergePins } from "../src/border-search.ts";

test("rings interleave selected quadrants, reach edges and include distant coordinates", () => {
  for (let mask=1; mask<=15; mask++) {
    const seen=new Set();
    const count=tileCount(mask);
    for(const n of [0,1,2,3,4,5,6,7,8,9,10,count-2,count-1]) {
      const t=tileAt(mask,n);
      assert.ok(mask & t.quadrants);
      assert.equal(t.quadrants,1 << (Number(t.centerX>=0)+2*Number(t.centerZ>=0)));
      assert.ok(Math.max(Math.abs(t.centerX),Math.abs(t.centerZ))+t.radius<=BORDER);
      seen.add(t.centerX+","+t.centerZ);
    }
    assert.equal(seen.size,13);
    const last=tileAt(mask,count-1);
    assert.equal(Math.abs(last.centerZ)+last.radius,BORDER-Number(last.centerZ>0));
  }
  const i=Math.floor(5000000/16384), j=Math.floor(400000/16384);
  const t=tileAt(8,i*i+j);
  assert.ok(Math.abs(t.centerX-5000000)<=8192 && Math.abs(t.centerZ-400000)<=8192);
  assert.throws(()=>tileAt(8,tileCount(8)));
});

test("checkpoint resumes after completed tile, retries interrupted tile, isolates requests",async()=>{
  const data = new Map();
  globalThis.localStorage={getItem:k=>data.get(k),setItem:(k,v)=>data.set(k,v)};
  const req={quadrants:10,primary:-1,seed:"abc"};
  let calls=[],paused=false;
  const search=async t=>{
    calls.push(t.quadrants);
    if(calls.length===2){paused=true;throw "Search cancelled.";}
    paused=calls.length===3;
    return {seed:"1",candidates:[],deepChecked:3};
  };
  const run=q=>scanBorder(q,search,()=>true,()=>paused,()=>{});
  assert.equal((await run(req)).tilesDone,1);
  paused=false;
  await assert.rejects(run({...req,seed:"other"}));
  assert.equal((await run(req)).deepChecked,6);
  assert.deepEqual(calls,[8,2,2]);
});

test("retain best global scores and deduplicate overlapping tiles",()=>{
  const pin=(x,rankScore)=>({position:{x,z:0},rankScore});
  const best=mergePins([pin(300,0.2)],[pin(301,0.1),pin(5000000,0.01)],true);
  assert.deepEqual(best.map(p=>p.position.x),[5000000,301]);
  assert.equal(best[0].distanceFromCenter,5000000);
});

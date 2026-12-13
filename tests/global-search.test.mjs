import test from "node:test";
import assert from "node:assert/strict";
import {scanBorder, BORDER} from "../src/border-search.ts";
import {waterMask} from "../src/water-mask.ts";

test("global Deep carries one pool across tiles and resumes from the unverified checkpoint",async()=>{
  let raw=null;
  globalThis.localStorage={getItem:()=>raw,setItem:(_,s)=>{raw=s;}};
  let tiles=0,checks=0,stop=3;
  const search=async q=>{
    if(q.verifyPool){
      checks++;
      assert.equal(q.globalPool.length,tiles);
      return {candidates:[{position:{x:1,z:2}}],deepChecked:tiles};
    }
    assert.equal(q.globalPool.length,tiles);
    tiles++;
    return {seed:"1",globalPool:[...q.globalPool,{x:tiles,z:0,quality:1}],candidates:[]};
  };
  const scan=()=>scanBorder({seed:"1",quadrants:15,radius:BORDER,primary:-1,deepSearch:true},
    search,()=>true,()=>tiles>=stop,()=>{});
  assert.equal((await scan()).deepChecked,3);
  assert.equal(checks,1);
  stop=5;
  assert.equal((await scan()).deepChecked,5);
  assert.equal(checks,2);
  assert.equal(JSON.parse(raw).result.globalPool.length,5);
});
test("water mask preserves hidden columns and rejects sky and HUD",()=>{
  const data=new Uint8ClampedArray(160*84*4);
  for(let i=0;i<data.length;i+=4)data[i+2]=240;
  const skyline=Array(24).fill(0);
  skyline[11]=null;
  const mask=waterMask(data,160,84,skyline,95);
  assert.equal(mask.length,384);
  assert.equal(mask[2*24+12],-1);
  assert.equal(mask[12*24+11],-1);
  assert.equal(mask[12*24+12],1);
  assert.equal(mask[15*24+12],-1);
});

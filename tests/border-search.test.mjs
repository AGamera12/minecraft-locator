import test from "node:test";
import assert from "node:assert/strict";
import { tileAt, tileCount, tileOrder, tileOrderForRadiusBand, BORDER, DEFAULT_MAX_COORD, scanBorder, mergePins, rankVariantCandidates } from "../src/border-search.ts";
import { biomeAvailableInVersion, biomePalette, biomeRegistry, biomeUnavailableReason, biomesForDimensions } from "../src/biome-registry.ts";
import { generationBundleLabel, versionBundleFor, versionBundles } from "../src/version-bundles.ts";

test("generation bundle choices cover exact releases and keep Pale Garden version-gated",()=>{
  assert.equal(versionBundles.length,3);
  assert.deepEqual(versionBundles.map(bundle=>bundle.versions.length),[8,4,3]);
  assert.deepEqual(versionBundles.flatMap(bundle=>bundle.versions).sort(),[
    "1.20.4","1.20.5","1.20.6","1.21","1.21.1","1.21.2","1.21.3","1.21.4",
    "1.21.5","1.21.6","1.21.7","1.21.8","1.21.9","1.21.10","1.21.11",
  ].sort());
  for(const version of versionBundles[0].versions)assert.equal(versionBundleFor(version)?.id,"bundle_1_21_4_to_1_21_11");
  for(const version of versionBundles[1].versions)assert.equal(versionBundleFor(version)?.id,"bundle_1_21_to_1_21_3");
  for(const version of versionBundles[2].versions)assert.equal(versionBundleFor(version)?.id,"bundle_1_20_4_to_1_20_6");
  assert.equal(generationBundleLabel("1.21.11"),"1.21.4–1.21.11 (Pale Garden generation)");
  const paleGarden=biomeRegistry.find(biome=>biome.id===186);
  assert.equal(paleGarden?.minBundle,versionBundleFor("1.21.11")?.id);
  assert.equal(biomeAvailableInVersion(paleGarden,"1.21.3"),false);
  assert.equal(biomeAvailableInVersion(paleGarden,"1.21.4"),true);
  assert.equal(biomeUnavailableReason(paleGarden,"1.21.3"),"requires 1.21.4+");
  assert.equal(biomeUnavailableReason(biomeRegistry.find(biome=>biome.id===47),"1.21.11"),"not generated in current Java versions");
  assert.deepEqual(biomesForDimensions(["nether"]).map(biome=>biome.id),[8,170,171,172,173]);
  assert.deepEqual(biomesForDimensions(["end"]).map(biome=>biome.id),[9,40,41,42,43]);
  assert.ok(biomesForDimensions(["overworld"]).some(biome=>biome.id===186));
});

test("every registered Cubiomes biome has a dimension, category and palette color",()=>{
  const ids=biomeRegistry.map(biome=>biome.id);
  assert.equal(new Set(ids).size,ids.length);
  assert.equal(new Set(biomeRegistry.map(biome=>biome.color)).size,ids.length);
  assert.deepEqual(Object.keys(biomePalette).map(Number).sort((a,b)=>a-b),[...ids].sort((a,b)=>a-b));
  for(const biome of biomeRegistry){
    assert.ok(["overworld","nether","end"].includes(biome.dimension));
    assert.ok(biome.category.length>0);
    assert.match(biomePalette[biome.id][1],/^#[\da-f]{6}$/i);
  }
});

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

test("world scan defaults to 12M, permits 30M, and prioritizes SMP corridors",()=>{
  assert.equal(tileCount(8,DEFAULT_MAX_COORD),537289);
  assert.equal(tileCount(8,30_000_000),Math.ceil(30_000_000/16384)**2);
  const order=tileOrder(8,DEFAULT_MAX_COORD,"unstable_smp");
  assert.equal(order.length,537289);
  for(const index of order.slice(0,100)){
    const tile=tileAt(8,index,DEFAULT_MAX_COORD);
    const x=Math.abs(tile.centerX),z=Math.abs(tile.centerZ);
    assert.ok(x<=32768||z<=32768||Math.abs(x-z)<=32768);
  }
  assert.deepEqual([...tileOrder(8,DEFAULT_MAX_COORD,"normal_world").slice(0,12)],
    [0,1,2,3,4,5,6,7,8,9,10,11]);
});

test("origin-centered presets cover their selected distance with appropriately sized tiles",()=>{
  for(const distance of [4096,8192,16384,32768,65536,131072,250_000,500_000,750_000,1_000_000,2_000_000,3_000_000,4_000_000,5_000_000,7_000_000,10_000_000,12_000_000,15_000_000,20_000_000,25_000_000,30_000_000]){
    assert.equal(tileCount(8,distance),Math.ceil(distance/Math.min(16384,distance))**2);
    const tile=tileAt(8,0,distance);
    assert.equal(tile.radius,Math.min(8192,distance/2));
    assert.ok(Math.abs(tile.centerX)+tile.radius<=distance);
    assert.ok(Math.abs(tile.centerZ)+tile.radius<=distance);
    assert.equal(tile.quadrants,8);
  }
});

test("world scan forwards numeric distance limits to the ring search",async()=>{
  const data=new Map();
  globalThis.localStorage={getItem:k=>data.get(k),setItem:(k,v)=>data.set(k,v)};
  for(const distance of [250_000,500_000,750_000,1_000_000,2_000_000,3_000_000,4_000_000,5_000_000,7_000_000,10_000_000,12_000_000,15_000_000,20_000_000,25_000_000,30_000_000]){
    data.clear();
    let paused=false;
    let scanned;
    const request={seed:"1",version:"1.21.3",primary:7,radius:2048,
      worldScanDistance:distance,maxCoord:distance,quadrants:8};
    const result=await scanBorder(request,async tile=>{
      scanned=tile;
      paused=true;
      return {seed:"1",origin:{x:0,z:0},size:1,step:1024,cells:[0],candidates:[]};
    },()=>true,()=>paused,()=>{});
    assert.equal(scanned.worldScanDistance,distance);
    assert.equal(scanned.maxCoord,distance);
    assert.equal(result.tilesTotal,tileCount(8,distance));
  }
});

test("radius bands retain only intersecting tiles and preserve selected quadrants",()=>{
  // The coordinate cap is square, so the first tile still reaches the 5k
  // radial band at its outer corner.
  assert.deepEqual([...tileOrderForRadiusBand(8,4096,"normal_world",5000)],[0]);
  const all=tileOrder(8,32768,"normal_world");
  const band=tileOrderForRadiusBand(8,32768,"normal_world",2000,5000);
  assert.ok(band.length>0&&band.length<all.length);
  for(const index of band){
    const tile=tileAt(8,index,32768);
    assert.ok(8&tile.quadrants);
  }
});

test("multi-seed and dimension results retain per-group rankings and combined order",()=>{
  const groups=[
    {seed:"10",dimension:"overworld",candidates:[{position:{x:1,z:0},rankScore:.7}]},
    {seed:"20",dimension:"nether",candidates:[{position:{x:2,z:0},rankScore:.9},{position:{x:3,z:0},rankScore:.8}]},
  ];
  assert.deepEqual(rankVariantCandidates(groups,2).map(p=>[p.seed,p.dimension,p.rankScore]),
    [["20","nether",.9],["20","nether",.8]]);
  assert.deepEqual(groups.map(g=>g.candidates.length),[1,2]);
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

test("incompatible scan checkpoint versions are rejected explicitly",async()=>{
  const data=new Map([["area-border-v1",JSON.stringify({version:1,signature:"old",result:{}})]]);
  globalThis.localStorage={getItem:k=>data.get(k),setItem:(k,v)=>data.set(k,v)};
  await assert.rejects(
    scanBorder({quadrants:8,primary:7,radius:DEFAULT_MAX_COORD,maxCoord:DEFAULT_MAX_COORD},
      async()=>({candidates:[]}),()=>true,()=>false,()=>{}),
    /incompatible format/,
  );
});

test("retain best global scores and deduplicate overlapping tiles",()=>{
  const pin=(x,rankScore)=>({position:{x,z:0},rankScore});
  const best=mergePins([pin(300,0.2)],[pin(301,0.1),pin(5000000,0.01)],true);
  assert.deepEqual(best.map(p=>p.position.x),[300,5000000]);
  assert.equal(best[0].distanceFromCenter,300);
});

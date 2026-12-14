import type { SearchGroup, SearchRequest, SearchResult } from "./area-search";
import { generationBundleLabel } from "./version-bundles.ts";

export const BORDER = 29_999_984;
export const DEFAULT_MAX_COORD = 12_000_000;
const MAX_COORD = 30_000_000;
const RADIUS = 8192;
const MIN_WORLD_SCAN_DISTANCE = 4096;
const KEY = "area-border-v1";
const CHECKPOINT_VERSION = 2;

function quadrants(mask: number) {
  const bits = [8, 2, 1, 4].filter(bit => mask & bit);
  if (!bits.length) throw new Error("Select at least one quadrant.");
  return bits;
}

function sideFor(maxCoord: number) {
  if (!Number.isInteger(maxCoord) || maxCoord < MIN_WORLD_SCAN_DISTANCE || maxCoord > MAX_COORD)
    throw new RangeError("Invalid world-scan limit");
  return Math.ceil(maxCoord / tileWidthFor(maxCoord));
}

function tileRadiusFor(maxCoord: number) {
  return Math.min(RADIUS, maxCoord / 2);
}

function tileWidthFor(maxCoord: number) {
  return tileRadiusFor(maxCoord) * 2;
}

export function tileCount(mask: number, maxCoord = BORDER) {
  return sideFor(maxCoord) ** 2 * quadrants(mask).length;
}

// Ring r adds 2r+1 squares per quadrant. Derive a tile directly from the
// checkpoint, without allocating a route or replaying earlier rings.
export function tileAt(mask: number, index: number, maxCoord = BORDER) {
  const bits = quadrants(mask);
  sideFor(maxCoord);
  const tileRadius = tileRadiusFor(maxCoord);
  const tileWidth = tileRadius * 2;
  if (!Number.isInteger(index) || index < 0 || index >= tileCount(mask, maxCoord))
    throw new RangeError("Invalid tile index");
  const bit = bits[index % bits.length];
  const n = Math.floor(index / bits.length);
  const ring = Math.floor(Math.sqrt(n));
  const offset = n - ring ** 2;
  const x = offset <= ring ? ring : 2 * ring - offset;
  const z = offset <= ring ? offset : ring;
  // The final tile overlaps the preceding one to keep all pins inside the border.
  const center = (i: number, positive: number) => positive
    ? Math.min(i * tileWidth + tileRadius, maxCoord - 1 - tileRadius)
    : Math.max(-i * tileWidth - tileRadius, -maxCoord + tileRadius);
  return { centerX: center(x, bit & 10), centerZ: center(z, bit & 12),
    radius: tileRadius, quadrants: bit };
}

function corridorPriority(mask: number, index: number, maxCoord: number) {
  const bits = quadrants(mask);
  const n = Math.floor(index / bits.length);
  const ring = Math.floor(Math.sqrt(n));
  const offset = n - ring ** 2;
  const x = offset <= ring ? ring : 2 * ring - offset;
  const z = offset <= ring ? offset : ring;
  const tileRadius = tileRadiusFor(maxCoord);
  const tileWidth = tileRadius * 2;
  const limit = maxCoord - 1 - tileRadius;
  const wx = Math.min(x * tileWidth + tileRadius, limit);
  const wz = Math.min(z * tileWidth + tileRadius, limit);
  const ax = Math.abs(wx), az = Math.abs(wz);
  const axis = ax <= 32_768 || az <= 32_768;
  const diagonal = Math.abs(ax - az) <= 32_768;
  return axis || diagonal ? 0 : 1;
}

export function tileOrder(mask: number, maxCoord: number, mode: "normal_world" | "unstable_smp") {
  const total = tileCount(mask, maxCoord);
  const order = new Uint32Array(total);
  if (mode === "normal_world") {
    for (let index = 0; index < total; index++) order[index] = index;
    return order;
  }
  let cursor = 0;
  for (const priority of [0, 1]) {
    for (let index = 0; index < total; index++) {
      if (corridorPriority(mask, index, maxCoord) === priority) order[cursor++] = index;
    }
  }
  return order;
}

function tileIntersectsBand(tile: ReturnType<typeof tileAt>, minimum?:number, maximum?:number) {
  const nearX=Math.max(0,Math.abs(tile.centerX)-tile.radius);
  const nearZ=Math.max(0,Math.abs(tile.centerZ)-tile.radius);
  const farX=Math.abs(tile.centerX)+tile.radius;
  const farZ=Math.abs(tile.centerZ)+tile.radius;
  const closest=Math.hypot(nearX,nearZ);
  const farthest=Math.hypot(farX,farZ);
  return (minimum===undefined||farthest>=minimum) && (maximum===undefined||closest<=maximum);
}

export function tileOrderForRadiusBand(
  mask:number,
  maxCoord:number,
  mode:"normal_world"|"unstable_smp",
  minimum?:number,
  maximum?:number,
) {
  const all=tileOrder(mask,maxCoord,mode);
  if(minimum===undefined&&maximum===undefined)return all;
  return all.filter(index=>tileIntersectsBand(
    tileAt(mask,index,maxCoord),minimum,maximum,
  ));
}

type Pin = SearchResult["candidates"][number];

export function rankVariantCandidates(groups: SearchGroup[], limit: number) {
  return groups.flatMap(group=>group.candidates.map(candidate=>({
    ...candidate,seed:group.seed,dimension:group.dimension,
  }))).sort((a,b)=>
    (b.rankScore ?? -Infinity)-(a.rankScore ?? -Infinity)
    || (a.nearbyDistance ?? a.distanceFromCenter)-(b.nearbyDistance ?? b.distanceFromCenter)
    || a.position.x-b.position.x || a.position.z-b.position.z)
    .slice(0,limit);
}

export function mergePins(existing: Pin[], incoming: Pin[], visual: boolean, limit = 48) {
  const pins = [...existing, ...incoming].map(pin => ({
    ...pin, distanceFromCenter: Math.round(Math.hypot(pin.position.x, pin.position.z)),
  }));
  pins.sort((a,b) => (visual
    ? Number(!!b.poses?.length) - Number(!!a.poses?.length)
      || (b.rankScore ?? -Infinity) - (a.rankScore ?? -Infinity)
    : (a.nearbyDistance ?? 0) - (b.nearbyDistance ?? 0))
    || a.distanceFromCenter - b.distanceFromCenter);
  const best: Pin[] = [];
  for (const pin of pins) {
    if (best.some(p => Math.hypot(p.position.x - pin.position.x,
      p.position.z - pin.position.z) < (visual ? 160 : 128))) continue;
    best.push(pin);
    if (best.length === limit) break;
  }
  return best;
}

export function forgetBorder() {
  if(typeof localStorage.key!=="function") {
    localStorage.removeItem(KEY);
    return;
  }
  for(let index=localStorage.length-1;index>=0;index--) {
    const key=localStorage.key(index);
    if(key?.startsWith(KEY))localStorage.removeItem(key);
  }
}

export async function scanBorder(request: SearchRequest,
  search: (tile: SearchRequest) => Promise<SearchResult>,
  active: () => boolean, paused: () => boolean, update: (message: string, verifying?:boolean) => void) {
  const mask = request.quadrants ?? 15;
  const maxCoord = request.worldScanDistance ?? request.maxCoord ?? DEFAULT_MAX_COORD;
  const mode = request.searchMode ?? "normal_world";
  const order = tileOrderForRadiusBand(mask,maxCoord,mode,request.minRadius,request.maxRadius);
  const total = order.length;
  if(total===0) {
    return {
      seed:request.seed,version:request.version,generationBundle:generationBundleLabel(request.version),
      origin:{x:0,z:0},size:1,step:1024,cells:[0],candidates:[],
      surface:true,tilesDone:0,tilesTotal:0,
    };
  }
  const pooled = request.primary === -1 && request.deepSearch;
  const signature = JSON.stringify(request);
  const started = performance.now();
  const checkpointKey=request.checkpointNamespace
    ? `${KEY}-${request.checkpointNamespace.replace(/[^a-zA-Z0-9_-]/g,"_")}`
    : KEY;
  const raw = localStorage.getItem(checkpointKey);
  const saved = raw ? JSON.parse(raw) : null;
  if (saved && saved.version !== CHECKPOINT_VERSION)
    throw new Error("This scan checkpoint uses an incompatible format. Clear saved scan progress to start again.");
  let result: SearchResult | undefined = saved?.signature === signature ? saved.result : undefined;
  let done = result?.tilesDone ?? 0;
  const initial = done;
  if (saved && !result)
    throw new Error("Another scan is paused. Use the same settings and frames or clear saved scan progress first.");
  if (pooled && result && !result.globalPool)
    throw new Error("This checkpoint predates global verification. Clear it to start a new pool.");
  while (active() && done < total && !paused()) {
    const tile = tileAt(mask, order[done], maxCoord);
    const reach = Math.min(maxCoord, tileWidthFor(maxCoord) * Math.floor(Math.sqrt(done / quadrants(mask).length)));
    const best = result?.candidates[0]?.position;
    const speed = done > initial
      ? ` · ${((done-initial)*60000/(performance.now()-started)).toFixed(1)} tiles/min` : "";
    const filter = result?.biomeTested != null
      ? ` · ${result.biomePassed?.toLocaleString()} of ${result.biomeTested.toLocaleString()} locations passed biome rules` : "";
    update(`${done.toLocaleString()} of ${total.toLocaleString()} tiles sampled${speed}${filter}${pooled ? ` · ${result?.globalPool?.length ?? 0}/60 finalists` : ""} · ${mode === "normal_world" ? `completed rings to ${reach.toLocaleString()} blocks` : "uniform corridor-first traversal"} · scanning X ${tile.centerX}, Z ${tile.centerZ}`
      + (best ? ` · best so far X ${best.x}, Z ${best.z}` : ""));
    let part: SearchResult;
    try {
      part = await search({ ...request, ...tile, ...(pooled ? {globalPool:result?.globalPool ?? []} : {}) });
    } catch (error) {
      if (paused() && String(error).includes("Search cancelled")) break;
      throw error;
    }
    if (!active()) return;
    done++;
    const limit = request.debugMode || request.topK === 60 ? 60 : 10;
    const candidates = mergePins(result?.candidates ?? [], part.candidates, request.primary === -1, limit);
    // Map tiles are fetched on demand. Never save a world-sized raster.
    result = { seed: part.seed, version:part.version ?? request.version,
      generationBundle:part.generationBundle ?? generationBundleLabel(request.version),
      surface: true, candidates, globalPool:part.globalPool,
      origin: candidates[0]?.position ?? {x: 0, z: 0}, size: 1, step: 1024, cells: [0],
      deepChecked: (result?.deepChecked ?? 0) + (part.deepChecked ?? 0),
      biomeTested: part.biomeTested == null ? undefined : (result?.biomeTested ?? 0) + part.biomeTested,
      biomePassed: part.biomePassed == null ? undefined : (result?.biomePassed ?? 0) + part.biomePassed,
      tilesDone: done, tilesTotal: total };
    try {
      localStorage.setItem(checkpointKey, JSON.stringify({version:CHECKPOINT_VERSION, signature, result}));
    } catch {
      throw new Error("Cannot write the checkpoint. Free local storage and resume from the last saved tile.");
    }
  }
  if (active() && pooled && result?.globalPool?.length) {
    update(`Verifying ${result.globalPool.length} global finalists · ${done.toLocaleString()} tiles sampled · ${request.vanilla?"Java base noise":"estimated heights"}`, true);
    const verified=await search({...request,centerX:0,centerZ:0,radius:RADIUS,
      globalPool:result.globalPool,verifyPool:true});
    if(!active()) return;
    return {...result, globalPool:undefined, candidates:verified.candidates,deepChecked:verified.deepChecked,
      origin:verified.candidates[0]?.position ?? result.origin};
  }
  return result;
}

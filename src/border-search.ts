import type { SearchRequest, SearchResult } from "./area-search";

export const BORDER = 29_999_984;
const RADIUS = 8192;
const WIDTH = 2 * RADIUS;
const SIDE = Math.ceil(BORDER / WIDTH);
const KEY = "area-border-v1";

function quadrants(mask: number) {
  const bits = [8, 2, 1, 4].filter(bit => mask & bit);
  if (!bits.length) throw new Error("Select at least one quadrant.");
  return bits;
}

export function tileCount(mask: number) {
  return SIDE ** 2 * quadrants(mask).length;
}

// Ring r adds 2r+1 squares per quadrant. Derive a tile directly from the
// checkpoint, without allocating a route or replaying earlier rings.
export function tileAt(mask: number, index: number) {
  const bits = quadrants(mask);
  if (!Number.isInteger(index) || index < 0 || index >= tileCount(mask))
    throw new RangeError("Invalid tile index");
  const bit = bits[index % bits.length];
  const n = Math.floor(index / bits.length);
  const ring = Math.floor(Math.sqrt(n));
  const offset = n - ring ** 2;
  const x = offset <= ring ? ring : 2 * ring - offset;
  const z = offset <= ring ? offset : ring;
  // The final tile overlaps the preceding one to keep all pins inside the border.
  const center = (i: number, positive: number) => positive
    ? Math.min(i * WIDTH + RADIUS, BORDER - 1 - RADIUS)
    : Math.max(-i * WIDTH - RADIUS, -BORDER + RADIUS);
  return { centerX: center(x, bit & 10), centerZ: center(z, bit & 12),
    radius: RADIUS, quadrants: bit };
}

type Pin = SearchResult["candidates"][number];

export function mergePins(existing: Pin[], incoming: Pin[], visual: boolean) {
  const pins = [...existing, ...incoming.map(pin => ({
    ...pin, distanceFromCenter: Math.round(Math.hypot(pin.position.x, pin.position.z)),
  }))];
  pins.sort((a,b) => (visual
    ? Number(!!b.poses?.length) - Number(!!a.poses?.length)
      || (a.rankScore ?? Infinity) - (b.rankScore ?? Infinity)
    : (a.nearbyDistance ?? 0) - (b.nearbyDistance ?? 0))
    || a.distanceFromCenter - b.distanceFromCenter);
  const best: Pin[] = [];
  for (const pin of pins) {
    if (best.some(p => Math.hypot(p.position.x - pin.position.x,
      p.position.z - pin.position.z) < (visual ? 160 : 128))) continue;
    best.push(pin);
    if (best.length === 48) break;
  }
  return best;
}

export function forgetBorder() {
  localStorage.removeItem(KEY);
}

export async function scanBorder(request: SearchRequest,
  search: (tile: SearchRequest) => Promise<SearchResult>,
  active: () => boolean, paused: () => boolean, update: (message: string, verifying?:boolean) => void) {
  const mask = request.quadrants ?? 15;
  const total = tileCount(mask);
  const pooled = request.primary === -1 && request.deepSearch;
  const signature = JSON.stringify(request);
  const started = performance.now();
  const raw = localStorage.getItem(KEY);
  const saved = raw ? JSON.parse(raw) : null;
  let result: SearchResult | undefined = saved?.signature === signature ? saved.result : undefined;
  let done = result?.tilesDone ?? 0;
  const initial = done;
  if (saved && !result)
    throw new Error("Another scan is paused. Use the same settings and frames or clear saved scan progress first.");
  if (pooled && result && !result.globalPool)
    throw new Error("This checkpoint predates global verification. Clear it to start a new pool.");
  while (active() && done < total && !paused()) {
    const tile = tileAt(mask, done);
    const reach = Math.min(BORDER, WIDTH * Math.floor(Math.sqrt(done / quadrants(mask).length)));
    const best = result?.candidates[0]?.position;
    const speed = done > initial
      ? ` · ${((done-initial)*60000/(performance.now()-started)).toFixed(1)} tiles/min` : "";
    const filter = result?.biomeTested != null
      ? ` · ${result.biomePassed?.toLocaleString()} of ${result.biomeTested.toLocaleString()} locations passed biome rules` : "";
    update(`${done.toLocaleString()} of ${total.toLocaleString()} tiles sampled${speed}${filter}${pooled ? ` · ${result?.globalPool?.length ?? 0}/60 finalists` : ""} · completed rings to ${reach.toLocaleString()} blocks · scanning X ${tile.centerX}, Z ${tile.centerZ}`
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
    const candidates = mergePins(result?.candidates ?? [], part.candidates, request.primary === -1);
    // Map tiles are fetched on demand. Never save a world-sized raster.
    result = { seed: part.seed, surface: true, candidates, globalPool:part.globalPool,
      origin: candidates[0]?.position ?? {x: 0, z: 0}, size: 1, step: 1024, cells: [0],
      deepChecked: (result?.deepChecked ?? 0) + (part.deepChecked ?? 0),
      biomeTested: part.biomeTested == null ? undefined : (result?.biomeTested ?? 0) + part.biomeTested,
      biomePassed: part.biomePassed == null ? undefined : (result?.biomePassed ?? 0) + part.biomePassed,
      tilesDone: done, tilesTotal: total };
    try {
      localStorage.setItem(KEY, JSON.stringify({signature, result}));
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

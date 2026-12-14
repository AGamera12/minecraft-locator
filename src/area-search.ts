import { usableProfile } from "./photo-relief";
import { invoke } from "@tauri-apps/api/core";
import { setupBiomeMap } from "./biome-map";
import type { MapPoint } from "./biome-map";
import { biomeAvailableInVersion, biomeUnavailableReason, biomesForDimensions, biomeRegistry } from "./biome-registry";
import { generationBundleLabel } from "./version-bundles";

export const biomes = biomeRegistry.map(({ id, label }) => [id, label] as const);

type PoolEntry = {x:number; z:number; quality:number};
export type SearchMode = "normal_world" | "unstable_smp";
export type Dimension = "overworld" | "nether" | "end";
export type StructureKind =
  | "village" | "ruined_portal" | "shipwreck" | "pillager_outpost" | "ancient_city"
  | "bastion_remnant" | "nether_fortress" | "stronghold" | "ocean_monument"
  | "woodland_mansion" | "desert_pyramid" | "jungle_temple" | "swamp_hut" | "end_city";
export interface StructureClue {
  kind: StructureKind;
  mode: "required" | "preferred" | "excluded";
  radiusBlocks: number;
  weight: number;
}
interface Candidate {
  signals?: {biome:number; structureScore:number; water:number|null; skyline:number; joint:number; reliefConfidence:number; waterlineConfidence:number; surfaceConfidence:number; multiViewConfidence:number; reliefElevationScore:number; waterlineShoreScore:number; surfaceVegetationScore:number; multiClipConsistencyScore:number; totalScore:number; source:string; anchor:MapPoint};
  position: MapPoint;
  distanceFromCenter: number;
  nearbyPosition: MapPoint | null;
  nearbyDistance: number | null;
  rankScore?: number;
  terrainFit?: string;
  poses?: {x:number; z:number; yaw:number; pitch:number; eye:number; error:number}[];
  skylinePreviews?: (number | null)[][];
  structureMatches?: {kind:StructureKind; distanceBlocks:number}[];
  seed?:string;
  dimension?:Dimension;
}

export interface SearchGroup {
  seed:string;
  dimension:Dimension;
  candidates:Candidate[];
}
export interface SearchResult {
  globalPool?:PoolEntry[];
  seed: string;
  version?:string;
  generationBundle?:string;
  origin: MapPoint;
  size: number;
  step: number;
  cells: number[];
  candidates: Candidate[];
  surface?: boolean;
  primarySamples?: number;
  nearbySamples?: number;
  deepChecked?: number;
  biomeTested?: number;
  biomePassed?: number;
  tilesDone?: number;
  tilesTotal?: number;
  groups?:SearchGroup[];
}

export interface SceneFeatures {
  horizonY:number; horizonConfidence:number; skyFraction:number; terrainFraction:number; thetaImg:number; cameraHeight:number;
  neuralValid?:number;
  reliefFlat:number; reliefUndulating:number; reliefSteep:number; elevationContrast:number; reliefConfidence:number;
  cliffRidge:number; valleyBasin:number; waterVisible:number; waterConfidence:number; waterObservability:number;
  shorelineConfidence:number; buildMaskConfidence:number; surfaceConfidence:number; foliageSwamp:number;
  foliageForest:number; foliageTaiga:number; surfaceGrass:number; surfaceMud:number;
  surfaceSand:number; surfaceGravel:number; surfaceStone:number; surfaceSnow:number;
  surfaceWater:number;
}

export interface SearchRequest {
  sceneFeatures?: SceneFeatures[];
  topK?: number;
  debugMode?: boolean;
  globalPool?:PoolEntry[];
  verifyPool?:boolean;
  waterMasks?:number[][];
  seed: string;
  version: string;
  centerX: number;
  centerZ: number;
  radius: number;
  primary: number;
  nearby: number | null;
  nearbyDistance: number;
  quadrants?: number;
  vanilla?: boolean;
  fov?: number;
  separation?: number;
  aspects?: number[];
  photoBiomes?: number[];
  photoRelief?: number[];
  deepSearch?: boolean;
  features?: number[][];
  surfaces?: number[][];
  clues?: [number,number][];
  biomeRadius?: number;
  photoProfiles?: (number | null)[][];
  photoCoast?: "mostly_land" | "water_surrounds";
  maxCoord?: number;
  worldScanDistance?:number;
  searchMode?: SearchMode;
  dimension?:Dimension;
  candidateDimensions?:Dimension[];
  candidateSeeds?:string[];
  minRadius?:number;
  maxRadius?:number;
  structures?:StructureClue[];
  structureAnchor?:MapPoint;
  cacheTiles?:boolean;
  checkpointNamespace?:string;
  // Keep at most K best candidate pins per tile before merging into the global Top 60.
  globalTileQuota?:number;
  // Scale skyline confidence only for frames with neuralValid === 0.
  fallbackSkylineWeight?:number;
  // Compactness/scene mix; defaults to 0.5.
  preRerankCompactnessWeight?:number;
  // Defaults to proximity_presence; centroid_offset scores per-biome centroid offsets.
  preRerankCompactnessMode?:"centroid_offset"|"proximity_presence";
}

export const searchBiomes = (request: SearchRequest) =>
  invoke<SearchResult>("search_biomes", { request });

function biomeName(id: number | null) {
  if (id===-1) return "Automatic landscape";
  return biomes.find(([key]) => key === id)?.[1] ?? "Any biome";
}

export function searchTitle(request: SearchRequest) {
  const name = biomeName(request.primary);
  return request.nearby === null ? name : `${name} near ${biomeName(request.nearby)}`;
}

export function setupAreaSearch(form: HTMLFormElement, world: HTMLFormElement) {
  const primary = document.querySelector<HTMLSelectElement>("#primary-biome")!;
  const nearby = document.querySelector<HTMLSelectElement>("#nearby-biome")!;
  const primarySearch = document.querySelector<HTMLInputElement>("#primary-biome-search")!;
  const nearbySearch = document.querySelector<HTMLInputElement>("#nearby-biome-search")!;
  const versionSelect = world.querySelector<HTMLSelectElement>("#versions")!;
  const bundleBadge = world.querySelector<HTMLOutputElement>("#version-bundle")!;
  const list = document.getElementById("area-candidates")!;
  const legend = document.getElementById("map-legend")!;
  const canvas = document.querySelector<HTMLCanvasElement>("#area-map")!;
  const summary = document.getElementById("result-summary")!;
  const map = setupBiomeMap(canvas);
  const preview = document.querySelector<HTMLElement>("#terrain-preview")!;
  const plot = preview.querySelector("canvas")!;
  const viewButtons = document.getElementById("terrain-preview-views")!;

  const dimensionBoxes = [...form.querySelectorAll<HTMLInputElement>('[name="area-dimension"]')];
  const searchBoxes = [primarySearch, nearbySearch];
  const biomeSelects = [primary, nearby];
  function refreshBiomeOptions() {
    const dimensions = new Set(dimensionBoxes.filter(box => box.checked).map(box => box.value));
    if (!dimensions.size) dimensions.add("overworld");
    const query = searchBoxes.map(input => input.value.trim().toLocaleLowerCase());
    biomeSelects.forEach((select, selectIndex) => {
      const selected = select.value;
      const options = document.createDocumentFragment();
      if (selectIndex !== 0) options.append(new Option("Any", ""));
      const selectedDimensions = (["overworld", "nether", "end"] as const)
        .filter(dimension => dimensions.has(dimension));
      const visible = biomesForDimensions(selectedDimensions)
        .filter(biome => String(biome.id) === selected
          || `${biome.key} ${biome.label}`.toLocaleLowerCase().includes(query[selectIndex]));
      for (const category of [...new Set(visible.map(biome => biome.category))]) {
        const group = document.createElement("optgroup");
        group.label = category;
        for (const biome of visible.filter(entry => entry.category === category)) {
          const unavailable = !biomeAvailableInVersion(biome,versionSelect.value);
          const reason = biomeUnavailableReason(biome,versionSelect.value);
          const label = unavailable ? `${biome.label} (${reason})` : biome.label;
          const option = new Option(`● ${label}`, String(biome.id));
          option.disabled = unavailable;
          option.style.color = biome.color;
          group.append(option);
        }
        options.append(group);
      }
      select.replaceChildren(options);
      if ([...select.options].some(option => option.value === selected)) select.value = selected;
      else if (selectIndex === 0 && select.options.length) select.selectedIndex = 0;
    });
  }
  function updateVersionBundle() {
    bundleBadge.textContent = `Bundle: ${generationBundleLabel(versionSelect.value)}`;
    refreshBiomeOptions();
  }
  for (const input of searchBoxes) input.addEventListener("input", refreshBiomeOptions);
  for (const box of dimensionBoxes) box.addEventListener("change", refreshBiomeOptions);
  versionSelect.addEventListener("change", updateVersionBundle);
  updateVersionBundle();
  primary.value = "7";

  const radius = form.elements.namedItem("radius") as HTMLSelectElement;
  const worldScanDistance = form.elements.namedItem("world-scan-distance") as HTMLSelectElement;
  const structurePicker = form.querySelector<HTMLElement>("#structure-picker")!;
  const structureRows = structurePicker.querySelector<HTMLElement>(".structure-rows")!;
  const structureKinds: [StructureKind,string][] = [
    ["village","Village"],["ruined_portal","Ruined Portal"],["shipwreck","Shipwreck"],
    ["pillager_outpost","Pillager Outpost"],["ancient_city","Ancient City"],
    ["bastion_remnant","Bastion Remnant"],["nether_fortress","Nether Fortress"],
    ["stronghold","Stronghold"],["ocean_monument","Ocean Monument"],
    ["woodland_mansion","Woodland Mansion"],["desert_pyramid","Desert Pyramid"],
    ["jungle_temple","Jungle Temple"],["swamp_hut","Swamp Hut"],["end_city","End City"],
  ];
  function addStructureRow(clue?: StructureClue) {
    const row=document.createElement("div");
    row.className="structure-clue-row";
    const kind=document.createElement("select");
    kind.setAttribute("aria-label","Structure");
    for(const [id,title] of structureKinds) kind.add(new Option(title,id));
    const mode=document.createElement("select");
    mode.setAttribute("aria-label","Structure rule");
    mode.add(new Option("Required nearby","required"));
    mode.add(new Option("Preferred nearby","preferred"));
    mode.add(new Option("Exclude nearby","excluded"));
    const distance=document.createElement("input");
    distance.type="range"; distance.min="0"; distance.max="2048"; distance.step="16";
    distance.setAttribute("aria-label","Maximum structure distance in blocks");
    const value=document.createElement("output");
    const weight=document.createElement("input");
    weight.type="range"; weight.min="0"; weight.max="1"; weight.step="0.05";
    weight.value=String(clue?.weight ?? 1);
    weight.setAttribute("aria-label","Preferred structure weight");
    const remove=document.createElement("button");
    remove.type="button"; remove.textContent="Remove clue";
    kind.value=clue?.kind ?? "village";
    mode.value=clue?.mode ?? "required";
    distance.value=String(clue?.radiusBlocks ?? 512);
    value.textContent=`${distance.value} blocks`;
    distance.addEventListener("input",()=>{value.textContent=`${distance.value} blocks`;});
    remove.addEventListener("click",()=>{row.remove(); form.dispatchEvent(new Event("input",{bubbles:true}));});
    row.append(kind,mode,distance,value,weight,remove);
    structureRows.append(row);
  }
  structurePicker.querySelector<HTMLButtonElement>(".add-structure-clue")!.addEventListener("click",()=>{
    addStructureRow();
    form.dispatchEvent(new Event("input",{bubbles:true}));
  });
  function syncRange() {
    const worldScan = !!worldScanDistance.value || Number(radius.value) >= 12_000_000;
    for (const name of ["center-x","center-z"]) {
      const field = form.elements.namedItem(name) as HTMLInputElement;
      field.disabled = worldScan;
      field.closest("label")!.hidden = worldScan;
    }
    document.getElementById("border-note")!.hidden = !worldScan;
    document.getElementById("forget-border")!.hidden = !worldScan;
    form.querySelector<HTMLButtonElement>('button[type="submit"]')!.textContent =
      worldScan ? "Start or resume scan" : "Find areas";
  }
  radius.addEventListener("change", syncRange);
  worldScanDistance.addEventListener("change", syncRange);
  function readRequest(): SearchRequest {
    const fields = new FormData(form);
    const worldFields = new FormData(world);
    return {
      quadrants: fields.getAll("area-quadrant").map(Number).reduce((a,b) => a | b, 0),
      seed: String(worldFields.get("world-seed")),
      version: String(worldFields.get("versions")),
      centerX: Number(fields.get("center-x")),
      centerZ: Number(fields.get("center-z")),
      radius: Number(fields.get("radius")),
      maxCoord: worldScanDistance.value
        ? Number(worldScanDistance.value)
        : Number(fields.get("radius")) >= 12_000_000 ? Number(fields.get("radius")) : 12_000_000,
      ...(worldScanDistance.value ? { worldScanDistance: Number(worldScanDistance.value) } : {}),
      dimension: (fields.getAll("area-dimension")[0] ?? "overworld") as Dimension,
      candidateDimensions: fields.getAll("area-dimension").map(String) as Dimension[],
      candidateSeeds: String(worldFields.get("candidate-seeds") ?? "")
        .split(/[,\n]/).map(seed=>seed.trim()).filter(Boolean),
      minRadius: fields.get("min-radius") ? Number(fields.get("min-radius")) : undefined,
      maxRadius: fields.get("max-radius") ? Number(fields.get("max-radius")) : undefined,
      structures: [...structureRows.querySelectorAll<HTMLElement>(".structure-clue-row")].map(row=>({
        kind: (row.querySelector("select")!.value) as StructureKind,
        mode: row.querySelectorAll("select")[1]!.value as StructureClue["mode"],
        radiusBlocks: Number(row.querySelector("input")!.value),
        weight: Number(row.querySelectorAll("input")[1]!.value),
      })),
      ...(fields.get("structure-anchor")==="search_center"
        ? {structureAnchor:{x:Number(fields.get("center-x") ?? 0),z:Number(fields.get("center-z") ?? 0)}}
        : {}),
      globalTileQuota: fields.get("global-tile-quota") ? Number(fields.get("global-tile-quota")) : undefined,
      cacheTiles: fields.get("cache-tiles") === "on",
      searchMode: String(fields.get("search-mode") ?? "normal_world") as SearchMode,
      primary: Number(primary.value),
      nearby: nearby.value === "" ? null : Number(nearby.value),
      nearbyDistance: Number(fields.get("nearby-distance")),
      debugMode: (form.elements.namedItem("debug-ranking") as HTMLInputElement)?.checked ?? false,
      topK: (form.elements.namedItem("debug-ranking") as HTMLInputElement)?.checked ? 60 : 10,
    };
  }

  function restoreRequest(request: SearchRequest) {
    const set = (owner: HTMLFormElement, name: string, value: string | number) => {
      const field = owner.elements.namedItem(name) as HTMLInputElement | HTMLSelectElement;
      field.value = String(value);
    };
    set(world, "world-seed", request.seed);
    set(world, "versions", request.version);
    set(form, "primary", request.primary===-1 ? 7 : request.primary);
    set(form, "nearby", request.nearby ?? "");
    set(form, "nearby-distance", request.nearbyDistance);
    set(form, "biome-radius", request.biomeRadius ?? 192);
    (form.elements.namedItem("biome-ranking-only") as HTMLInputElement).checked =
      request.biomeRadius == null && !!request.clues?.length;
    (form.elements.namedItem("debug-ranking") as HTMLInputElement).checked =
      request.debugMode === true || request.topK === 60;
    set(form, "photo-coast", request.photoCoast ?? "");
    set(form, "photo-depth", request.vanilla ? "vanilla" : request.deepSearch ? "deep" : "quick");
    set(form, "area-fov", request.fov ?? 95);
    set(form, "separation", request.separation ?? "");
    form.querySelectorAll<HTMLInputElement>('[name="area-quadrant"]').forEach(box => {
      box.checked = Boolean((request.quadrants ?? 15) & Number(box.value));
    });
    set(form, "center-x", request.centerX);
    set(form, "center-z", request.centerZ);
    set(form, "radius", request.radius);
    set(form, "world-scan-distance", request.worldScanDistance ?? "");
    set(form, "search-mode", request.searchMode ?? "normal_world");
    form.querySelectorAll<HTMLInputElement>('[name="area-dimension"]').forEach(box => {
      box.checked = (request.candidateDimensions ?? [request.dimension ?? "overworld"]).includes(box.value as Dimension);
    });
    (form.elements.namedItem("min-radius") as HTMLInputElement).value = String(request.minRadius ?? "");
    (form.elements.namedItem("max-radius") as HTMLInputElement).value = String(request.maxRadius ?? "");
    (form.elements.namedItem("global-tile-quota") as HTMLInputElement).value =
      String(request.globalTileQuota ?? "");
    (form.elements.namedItem("cache-tiles") as HTMLInputElement).checked = request.cacheTiles ?? false;
    (world.elements.namedItem("candidate-seeds") as HTMLTextAreaElement).value =
      (request.candidateSeeds ?? []).join("\n");
    structureRows.replaceChildren();
    for (const clue of request.structures ?? []) addStructureRow(clue);
    (form.elements.namedItem("structure-anchor") as HTMLSelectElement).value =
      request.structureAnchor ? "search_center" : "candidate";
    syncRange();
    updateVersionBundle();
  }

  function render(request: SearchRequest, result: SearchResult, labels: string[] = [], checkBlocks?: (index: number, x: number, z: number) => void) {
    const nearbyLabel = biomeName(request.nearby);
    const activeBundle=result.generationBundle ?? generationBundleLabel(request.version);
    const description = `Java ${result.version ?? request.version} · ${activeBundle} · seed ${result.seed}`;
    bundleBadge.textContent = `Bundle: ${activeBundle}`;
    const primaryLabel = biomeName(request.primary);
    if (result.tilesTotal) {
      summary.textContent = `${result.tilesDone === result.tilesTotal ? "Finished" : "Partial world scan"} · ${result.tilesDone?.toLocaleString()} of ${result.tilesTotal.toLocaleString()} tiles sampled · ${result.candidates.length} matches · ${description}`;
    } else if (!result.surface) {
      summary.textContent = `${result.candidates.length} saved candidate locations · ${description}. These pins came from the older height-based search. Search again to update them using surface biomes.`;
    } else if (result.candidates.length) {
      summary.textContent = `${result.candidates.length} candidate locations · ${description}${result.deepChecked ? ` · ${result.deepChecked} areas checked in detail` : ""}`;
    } else if (request.biomeRadius && !result.biomePassed) {
      summary.textContent = "No sampled locations met all biome rules. Check exclusions, increase the distance for required biomes or choose Ranking only.";
    } else {
      const reason = !result.primarySamples ? `No ${primaryLabel} samples in the search area.`
        : !result.nearbySamples ? `No ${nearbyLabel} samples near the search area.`
        : `Both biomes were sampled, but no pair was within ${request.nearbyDistance} blocks.`;
      summary.textContent = `${reason} Try a wider search, increase the allowed distance, or pan to another area.`;
    }
    if(result.groups?.length)summary.textContent+=` · ${result.groups.length} seed/dimension searches`;
    if (request.biomeRadius && result.biomeTested != null) {
      summary.textContent += ` · ${(result.biomePassed ?? 0).toLocaleString()} of ${result.biomeTested.toLocaleString()} sampled locations passed the ${request.biomeRadius}-block biome filter`;
    }
    if (result.candidates.some(c=>c.poses?.length)) summary.textContent += " · Fit scores are relative, not probabilities.";
    if (result.deepChecked) summary.textContent += " · Pins mark areas. Camera estimates below are approximate.";
    legend.textContent = `Blue highlight: ${primaryLabel}${request.nearby === null ? "" : ` · Purple highlight: ${nearbyLabel}`} · Dashed outline: searched area`;
    if(request.primary===-1) legend.textContent="Automatic landscape search · dashed square marks the search limits";
    if (result.tilesTotal) legend.textContent = "World scan · select a match to explore its surroundings.";
    list.replaceChildren();
    list.parentElement?.querySelector(".result-groups")?.remove();
    if(result.groups && result.groups.length>1) {
      const grouped=document.createElement("details");
      grouped.className="result-groups";
      const heading=document.createElement("summary");
      heading.textContent="Matches by seed and dimension";
      grouped.append(heading);
      const groups=document.createElement("div");
      for(const group of result.groups) {
        const section=document.createElement("section");
        const title=document.createElement("strong");
        title.textContent=`Seed ${group.seed} · ${group.dimension} · ${group.candidates.length} matches`;
        const values=document.createElement("ol");
        for(const candidate of group.candidates.slice(0,10)) {
          const item=document.createElement("li");
          item.textContent=`X ${candidate.position.x}, Z ${candidate.position.z}${candidate.rankScore===undefined?"":` · score ${candidate.rankScore.toFixed(4)}`}`;
          values.append(item);
        }
        section.append(title,values);
        groups.append(section);
      }
      grouped.append(groups);
      summary.after(grouped);
    }
    const rows: HTMLButtonElement[] = [];

    function showComparison(candidate: Candidate | undefined) {
      const pairs = candidate?.skylinePreviews ?? [];
      const observed = (request.photoProfiles ?? []).filter(usableProfile);
      preview.hidden = pairs.length === 0;
      viewButtons.replaceChildren();
      function draw(index: number) {
        const ctx = plot.getContext("2d")!;
        ctx.clearRect(0, 0, plot.width, plot.height);
        ctx.fillStyle = "#162131";
        ctx.fillRect(0, 0, plot.width, plot.height);
        const series = [observed[index] ?? [], pairs[index]];
        const values = series.flat().filter((value): value is number => value !== null);
        const low = Math.min(...values);
        const scale = Math.max(0.15, Math.max(...values) - low);
        for (const [layer, line] of series.entries()) {
          ctx.strokeStyle = layer === 0 ? "#83e1c0" : "#ffd088";
          ctx.lineWidth = 3;
          ctx.beginPath();
          let started = false;
          for (const [column, value] of line.entries()) {
            if (value === null) { started = false; continue; }
            const x = 12 + column * (plot.width - 24) / Math.max(1, line.length - 1);
            const y = plot.height - 12 - (value - low) / scale * (plot.height - 24);
            if (started) ctx.lineTo(x, y); else ctx.moveTo(x, y);
            started = true;
          }
          ctx.stroke();
        }
      }
      for (let i = 0; i < pairs.length; i++) {
        const button = document.createElement("button");
        button.type = "button";
        const pose = candidate?.poses?.[i];
        button.textContent = (labels[i] ?? `Profile ${i + 1}`) + (pose
          ? ` · estimated X ${pose.x}, Z ${pose.z} · yaw ${pose.yaw}° · pitch ${pose.pitch}° · ${(pose.error * 180 / Math.PI).toFixed(2)}° error` : "");
        button.addEventListener("click", () => draw(i));
        viewButtons.append(button);
        if (pose && checkBlocks) {
          const check = document.createElement("button");
          check.type = "button";
          check.textContent = "Verify with block rotations";
          check.onclick = () => checkBlocks(i, pose.x, pose.z);
          viewButtons.append(check);
        }
      }
      if (pairs.length) draw(0);
    }
    showComparison(undefined);
    list.parentElement?.querySelector(".result-actions")?.remove();

    function selectCandidate(index: number, centerOnMarker = false) {
      rows.forEach((row, i) => row.setAttribute("aria-pressed", String(i === index)));
      map.selectMarker(index, centerOnMarker);
      showComparison(result.candidates[index]);
    }

    result.candidates.forEach((candidate, index) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.setAttribute("aria-pressed", "false");
      const { x, z } = candidate.position;
      const second = candidate.nearbyPosition;
      const position = document.createElement("strong");
      position.textContent = `${index + 1}. X ${x}, Z ${z}`;
      const details = document.createElement("small");
      details.textContent = second
        ? `${nearbyLabel} at X ${second.x}, Z ${second.z} · ${candidate.nearbyDistance} blocks away`
        : `${candidate.distanceFromCenter} blocks from the search center`;
      if (candidate.signals) {
        const s=candidate.signals;
        const show=(v:number|null)=>v==null?"unknown":(100*v).toFixed(1);
        details.textContent += ` · Biomes ${show(s.biome)} · Water ${show(s.water)} · Skyline ${show(s.skyline)} · Joint ${show(s.joint)}`;
        if (request.debugMode || request.topK===60) {
          details.textContent += ` · Structure ${show(s.structureScore)} · Relief ${show(s.reliefElevationScore)} · Shore ${show(s.waterlineShoreScore)} · Vegetation ${show(s.surfaceVegetationScore)} · Consistency ${show(s.multiClipConsistencyScore)} · Total ${show(s.totalScore)}`;
          details.textContent += ` · Observability R/W/S/M ${show(s.reliefConfidence)}/${show(s.waterlineConfidence)}/${show(s.surfaceConfidence)}/${show(s.multiViewConfidence)}`;
        }
        details.title="Scores out of 100. Joint measures camera spacing and agreement of projected peaks. Water uses the sampled Y = 62 contour.";
      } else if (candidate.rankScore != null && candidate.poses?.length) {
        const degrees = candidate.rankScore * 180 / Math.PI;
        const fit = 100 / (1 + (degrees / 3) ** 2);
        details.textContent += ` · Fit ${fit.toFixed(1)}/100`;
        details.title = "Relative fit score. A 3° combined error scores 50. This is not a probability.";
      }
      if (candidate.terrainFit) details.textContent += ` · ${candidate.terrainFit}`;
      if (candidate.seed && (candidate.seed !== result.seed || candidate.dimension !== request.dimension))
        details.textContent += ` · ${candidate.seed} · ${candidate.dimension}`;
      if (candidate.structureMatches?.length)
        details.textContent += ` · Nearby: ${candidate.structureMatches.map(s=>`${structureKinds.find(([id])=>id===s.kind)?.[1] ?? s.kind} ${s.distanceBlocks} blocks`).join(", ")}`;
      button.append(position, details);
      button.addEventListener("click", () => selectCandidate(index, true));
      rows.push(button);
      item.append(button);
      const actions=document.createElement("div");
      actions.className="candidate-actions";
      const copy=document.createElement("button");
      copy.type="button"; copy.textContent="Copy teleport";
      copy.addEventListener("click",async()=>{
        const dimension=candidate.dimension ?? request.dimension ?? "overworld";
        const command=dimension==="overworld" ? `/tp ${x} ~ ${z}`
          : `/execute in minecraft:${dimension==="nether"?"the_nether":"the_end"} run tp @s ${x} ~ ${z}`;
        try { await navigator.clipboard.writeText(command); summary.textContent=`Copied: ${command}`; }
        catch(error) { summary.textContent=`Could not copy teleport command: ${error}`; }
      });
      const bookmark=document.createElement("button");
      bookmark.type="button"; bookmark.textContent="Bookmark";
      bookmark.addEventListener("click",()=>{
        try {
          const key="area-bookmarks-v1";
          const saved=JSON.parse(localStorage.getItem(key) ?? "[]") as unknown[];
          saved.push({seed:candidate.seed ?? result.seed,dimension:candidate.dimension ?? request.dimension ?? "overworld",x,z,savedAt:Date.now()});
          localStorage.setItem(key,JSON.stringify(saved));
          summary.textContent=`Bookmarked X ${x}, Z ${z}.`;
        } catch(error) { summary.textContent=`Could not save bookmark: ${error}`; }
      });
      actions.append(copy,bookmark);
      item.append(actions);
      list.append(item);
    });

    if(result.candidates.length) {
      const toolbar=document.createElement("div");
      toolbar.className="result-actions";
      for(const format of ["json","csv"] as const) {
        const exportButton=document.createElement("button");
        exportButton.type="button"; exportButton.textContent=`Export ${format.toUpperCase()}`;
        exportButton.addEventListener("click",()=>{
          const rows=result.candidates.map(c=>({seed:c.seed ?? result.seed,version:result.version ?? request.version,generationBundle:result.generationBundle ?? generationBundleLabel(request.version),dimension:c.dimension ?? request.dimension ?? "overworld",x:c.position.x,z:c.position.z,rankScore:c.rankScore,structures:c.structureMatches ?? []}));
          const csvCell=(value:unknown)=>`"${String(value).replace(/"/g,'""')}"`;
          const content=format==="json"?JSON.stringify(rows,null,2)
            :["seed,version,generationBundle,dimension,x,z,rankScore,structures",...rows.map(r=>[r.seed,r.version,r.generationBundle,r.dimension,r.x,r.z,r.rankScore ?? "",JSON.stringify(r.structures)].map(csvCell).join(","))].join("\n");
          const url=URL.createObjectURL(new Blob([content],{type:format==="json"?"application/json":"text/csv"}));
          const link=document.createElement("a"); link.href=url; link.download=`minecraft-locator-results.${format}`; link.click();
          URL.revokeObjectURL(url);
        });
        toolbar.append(exportButton);
      }
      list.before(toolbar);
    }

    map.show(result.seed, request.version, {
      worldScan: !!result.tilesTotal,
      dimension: request.dimension,
      origin: result.origin,
      size: result.size,
      step: result.step,
      biomes: result.cells.map((cell) => result.surface && cell === 1 ? request.primary : result.surface && cell === 2 ? request.nearby ?? 255 : 255),
    }, result.candidates, request.primary, request.nearby, selectCandidate);
    if (rows.length) selectCandidate(0);

  }

  return { syncRange, readRequest, restoreRequest, render, invalidateMap: map.reset, currentMapCenter: map.currentCenter };
}

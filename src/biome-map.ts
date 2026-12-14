import { invoke } from "@tauri-apps/api/core";

export interface MapPoint { x: number; z: number }
type MapDimension = "overworld" | "nether" | "end";

export interface BiomeMap {
  dimension?: MapDimension;
  worldScan?: boolean;
  origin: MapPoint;
  size: number;
  step: number;
  biomes: number[];
}

interface MapCandidate {
  position: MapPoint;
  nearbyPosition: MapPoint | null;
}

const palette: Record<number, readonly [string, string]> = {
  8: ["Nether wastes", "#b7473d"], 9: ["The End", "#c5bc9b"],
  41: ["Small End islands", "#bbb19c"], 42: ["End Midlands", "#c8bea7"],
  43: ["End Highlands", "#d0c4aa"],
  170: ["Soul Sand Valley", "#b08e8c"], 171: ["Crimson forest", "#8c3f56"],
  172: ["Warped forest", "#347d78"], 173: ["Basalt deltas", "#68656d"],
  0: ["Ocean", "#a9c5e1"], 1: ["Plains", "#c5d6a5"], 2: ["Desert", "#ecdbad"],
  3: ["Windswept hills", "#b9c9be"], 4: ["Forest", "#98bc9b"], 5: ["Taiga", "#85afaa"],
  6: ["Swamp", "#a2b198"], 7: ["River", "#89b2e0"], 10: ["Frozen ocean", "#c6d6e5"],
  11: ["Frozen river", "#aacaeb"], 12: ["Snowy plains", "#dde6ec"],
  14: ["Mushroom fields", "#c4a4b9"], 16: ["Beach", "#e7dcb8"], 21: ["Jungle", "#92ba83"],
  23: ["Sparse jungle", "#a4c391"], 24: ["Deep ocean", "#93adce"], 25: ["Stony shore", "#c5c6bd"],
  26: ["Snowy beach", "#e5e3d5"], 27: ["Birch forest", "#b0c9a0"], 29: ["Dark forest", "#84a38a"],
  30: ["Snowy taiga", "#b6cfd0"], 32: ["Old growth pine taiga", "#90a99c"],
  34: ["Windswept forest", "#a8b8ae"], 35: ["Savanna", "#d4d299"], 36: ["Savanna plateau", "#cbc68b"],
  37: ["Badlands", "#dfb597"], 38: ["Wooded badlands", "#ceab8e"],
  44: ["Warm ocean", "#9dced8"], 45: ["Lukewarm ocean", "#a2c9dc"], 46: ["Cold ocean", "#acc4dd"],
  48: ["Deep lukewarm ocean", "#9dbbd6"], 49: ["Deep cold ocean", "#95acc9"], 50: ["Deep frozen ocean", "#adbecf"],
  129: ["Sunflower plains", "#d2d69e"], 131: ["Windswept gravelly hills", "#aaafa7"],
  132: ["Flower forest", "#c2cca5"], 140: ["Ice spikes", "#d1e6f4"],
  155: ["Old growth birch forest", "#9ebc95"], 160: ["Old growth spruce taiga", "#8baea0"],
  163: ["Windswept savanna", "#d4cda0"], 165: ["Eroded badlands", "#d6a488"], 168: ["Bamboo jungle", "#a7bd85"],
  177: ["Meadow", "#bed3b0"], 178: ["Grove", "#c1d5ca"], 179: ["Snowy slopes", "#e2ebef"],
  180: ["Jagged peaks", "#c7d4dd"], 181: ["Frozen peaks", "#d3dfee"], 182: ["Stony peaks", "#bbbdc4"],
  184: ["Mangrove swamp", "#90bca8"], 185: ["Cherry grove", "#e3bbd1"],
};

const primaryColor = "#235889";
const nearbyColor = "#905078";
const WORLD = 30_000_000;
const TILE_SIZE = 64;
const MAX_TILES = 240;
const MAX_IN_FLIGHT = 4;
const mapColors = new Map<number, string>([
  [0, "#729ece"], [7, "#528fca"], [4, "#77a575"], [5, "#68968f"],
  [1, "#b3cf81"], [2, "#ead28d"], [12, "#dce9f1"], [185, "#deaac8"],
  [29, "#638b69"], [24, "#668ab5"], [37, "#dba37e"],
]);

interface TilePosition { x: number; z: number; step: number; dimension?:MapDimension }

interface CachedTile {
  data: BiomeMap;
  raster?: HTMLCanvasElement;
  highlighted: boolean;
}

const tileKey = ({ x, z, step, dimension="overworld" }: TilePosition) => `${dimension}/${step}/${x}/${z}`;
const number = new Intl.NumberFormat();

export function mapBiomeName(id: number) {
  return palette[id]?.[0] ?? (id === 255 ? "Unsampled" : `Biome ${id}`);
}

export function setupBiomeMap(canvas: HTMLCanvasElement) {
  const context = canvas.getContext("2d")!;
  const raster = document.createElement("canvas");
  const tileStatus = document.getElementById("map-tile-status")!;
  const cache = new Map<string, CachedTile>();
  const pending = new Set<string>();
  const failed = new Set<string>();
  let generation = 0;
  let inFlight = 0;
  let zoomStep = 4;
  let mapSeed = "";
  let mapVersion = "";
  let mapDimension:MapDimension="overworld";
  let renderFrame = 0;
  const coordinates = document.querySelector<HTMLOutputElement>("#map-coordinates")!;
  const scaleLabel = document.querySelector<HTMLOutputElement>("#map-scale")!;
  const highlight = document.querySelector<HTMLInputElement>("#map-highlight")!;
  const zoomIn = document.querySelector<HTMLButtonElement>("#map-zoom-in")!;
  const zoomOut = document.querySelector<HTMLButtonElement>("#map-zoom-out")!;
  const goTo = document.querySelector<HTMLFormElement>("#map-go-to")!;

  let grid: BiomeMap | undefined;
  let candidates: MapCandidate[] = [];
  let select: (index: number) => void = () => {};
  let primary = -1;
  let nearby: number | null = null;
  let selected = -1;
  let visibleMarkers: { x: number; y: number; index: number }[] = [];
  let center: MapPoint = { x: 0, z: 0 };
  let zoom = 1;
  let pointer: { id: number; x: number; y: number; travel: number } | undefined;

  const leftEdge = () => grid!.origin.x - grid!.step / 2;
  const topEdge = () => grid!.origin.z - grid!.step / 2;
  const extent = () => grid!.step * grid!.size;
  const fitPixels = () => Math.min(canvas.clientWidth, canvas.clientHeight);
  const scale = () => fitPixels() / extent() * zoom;
  const minZoom = () => extent() / (WORLD * 2);
  const maxZoom = () => Math.max(12, extent() * 2 / Math.max(1, fitPixels()));
  const screen = (point: MapPoint) => ({
    x: canvas.clientWidth / 2 + (point.x - center.x) * scale(),
    y: canvas.clientHeight / 2 + (point.z - center.z) * scale(),
  });
  const world = (x: number, y: number) => ({
    x: center.x + (x - canvas.clientWidth / 2) / scale(),
    z: center.z + (y - canvas.clientHeight / 2) / scale(),
  });

  function clampCenter() {
    center.x = Math.min(WORLD, Math.max(-WORLD, center.x));
    center.z = Math.min(WORLD, Math.max(-WORLD, center.z));
  }

  function paintRaster(target: HTMLCanvasElement, data: BiomeMap) {
    target.width = data.size;
    target.height = data.size;
    const context = target.getContext("2d")!;
    const rgba = context.createImageData(data.size, data.size);
    const colors = new Map<number, number>();
    data.biomes.forEach((id, index) => {
      let rgb = colors.get(id);
      if (rgb === undefined) {
        const color = id === 255 ? "#253240"
          : highlight.checked && id === primary ? primaryColor
          : highlight.checked && id === nearby ? nearbyColor
          : mapColors.get(id) ?? palette[id]?.[1] ?? "#a9b5b8";
        rgb = Number.parseInt(color.slice(1), 16);
        colors.set(id, rgb);
      }
      rgba.data[index * 4] = rgb >> 16;
      rgba.data[index * 4 + 1] = (rgb >> 8) & 255;
      rgba.data[index * 4 + 2] = rgb & 255;
      rgba.data[index * 4 + 3] = 255;
    });
    context.putImageData(rgba, 0, 0);
  }

  function scheduleDraw() {
    if (renderFrame) return;
    renderFrame = requestAnimationFrame(() => { renderFrame = 0; draw(); });
  }

  function visibleTiles(step: number, width: number, height: number) {
    const span = TILE_SIZE * step;
    const start = world(0, 0);
    const end = world(width, height);
    const positions: TilePosition[] = [];
    for (let z = Math.floor(Math.max(-WORLD, start.z) / span) * span; z < Math.min(WORLD, end.z); z += span) {
      for (let x = Math.floor(Math.max(-WORLD, start.x) / span) * span; x < Math.min(WORLD, end.x); x += span) {
        positions.push({ x, z, step, dimension:mapDimension });
      }
    }
    return positions;
  }

  function loadVisible(positions: TilePosition[]) {
    const span = TILE_SIZE * zoomStep;
    const missing = positions.filter((position) => !cache.has(tileKey(position)));
    const available = missing.filter((position) => !pending.has(tileKey(position)) && !failed.has(tileKey(position)));
    available.sort((a, b) =>
      Math.hypot(a.x + span / 2 - center.x, a.z + span / 2 - center.z) -
      Math.hypot(b.x + span / 2 - center.x, b.z + span / 2 - center.z)
    );
    for (const tile of available.slice(0, Math.max(0, MAX_IN_FLIGHT - inFlight))) {
      const current = generation;
      const key = tileKey(tile);
      pending.add(key);
      inFlight++;
      void invoke<BiomeMap>("read_biome_tile", {
        seed: mapSeed, version: mapVersion, tile:{...tile,dimension:mapDimension},
      })
        .then((data) => {
          if (current !== generation) return;
          cache.set(key, { data, highlighted: highlight.checked });
          while (cache.size > MAX_TILES) {
            const oldest = cache.keys().next().value;
            if (oldest) cache.delete(oldest);
          }
        })
        .catch(() => { if (current === generation) failed.add(key); })
        .finally(() => {
          inFlight--;
          if (current === generation) pending.delete(key);
          scheduleDraw();
        });
    }
    const status = missing.some((tile) => !failed.has(tileKey(tile)))
      ? "Loading visible biomes…"
      : missing.length ? "Some map tiles could not load." : "Surface biome map";
    if (tileStatus.textContent !== status) tileStatus.textContent = status;
  }

  function drawTile(entry: CachedTile) {
    const { data } = entry;
    if (!entry.raster || entry.highlighted !== highlight.checked) {
      entry.raster ??= document.createElement("canvas");
      paintRaster(entry.raster, data);
      entry.highlighted = highlight.checked;
    }
    const corner = screen(data.origin);
    const end = screen({ x: data.origin.x + data.size * data.step, z: data.origin.z + data.size * data.step });
    const left = Math.round(corner.x);
    const top = Math.round(corner.y);
    const width = Math.round(end.x) - left;
    const height = Math.round(end.y) - top;
    if (width > 0 && height > 0) context.drawImage(entry.raster, left, top, width, height);
  }

  function sampleAt(point: MapPoint) {
    if (Math.abs(point.x) >= WORLD || Math.abs(point.z) >= WORLD) return "Outside world bounds";
    for (let step = zoomStep; step <= 1_048_576; step *= 2) {
      const span = TILE_SIZE * step;
      const x = Math.floor(point.x / span) * span;
      const z = Math.floor(point.z / span) * span;
      const tile = cache.get(tileKey({ x, z, step, dimension:mapDimension }));
      if (tile) {
        const col = Math.floor((point.x - x) / step);
        const row = Math.floor((point.z - z) / step);
        return mapBiomeName(tile.data.biomes[row * TILE_SIZE + col]);
      }
    }
    return "Loading biome";
  }

  function draw() {
    if (!grid || !canvas.clientWidth || !canvas.clientHeight) return;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    const dpi = Math.min(window.devicePixelRatio || 1, 2);
    const backingWidth = Math.round(width * dpi);
    const backingHeight = Math.round(height * dpi);
    if (canvas.width !== backingWidth || canvas.height !== backingHeight) {
      canvas.width = backingWidth;
      canvas.height = backingHeight;
    }
    context.setTransform(dpi, 0, 0, dpi, 0, 0);
    context.fillStyle = "#253240";
    context.fillRect(0, 0, width, height);
    context.imageSmoothingEnabled = false;
    const edge = screen({ x: leftEdge(), z: topEdge() });
    const mapSize = extent() * scale();
    if (!grid.worldScan) context.drawImage(raster, edge.x, edge.y, mapSize, mapSize);
    const borderStart = screen({ x: -WORLD, z: -WORLD });
    const borderEnd = screen({ x: WORLD, z: WORLD });
    context.save();
    context.beginPath();
    context.rect(borderStart.x, borderStart.y, borderEnd.x - borderStart.x, borderEnd.y - borderStart.y);
    context.clip();
    zoomStep = Math.min(1_048_576, Math.max(4, 2 ** Math.floor(Math.log2(3 / scale()))));
    const visible = visibleTiles(zoomStep, width, height);
    for (let step = zoomStep * 8; step >= zoomStep; step /= 2) {
      for (const position of step === zoomStep ? visible : visibleTiles(step, width, height)) {
        const key = tileKey(position);
        const entry = cache.get(key);
        if (!entry) continue;
        cache.delete(key);
        cache.set(key, entry);
        drawTile(entry);
      }
    }
    loadVisible(visible);
    context.restore();
    // Distinguish the bounded candidate search from the surrounding seed map.
    context.strokeStyle = "#29495fe6";
    context.lineWidth = 2;
    context.setLineDash([6, 4]);
    if (!grid.worldScan) context.strokeRect(edge.x, edge.y, mapSize, mapSize);
    context.setLineDash([]);

    drawAxes(width, height);
    const chosen = candidates[selected];
    if (highlight.checked && chosen?.nearbyPosition) {
      const first = screen(chosen.position);
      const second = screen(chosen.nearbyPosition);
      context.strokeStyle = "#fff";
      context.lineWidth = 2;
      context.beginPath();
      context.moveTo(first.x, first.y);
      context.lineTo(second.x, second.y);
      context.stroke();
      marker(second.x, second.y, "•", nearbyColor);
    }
    visibleMarkers = [];
    const selectedPoint = chosen ? screen(chosen.position) : undefined;
    if (selectedPoint) visibleMarkers.push({ ...selectedPoint, index: selected });
    candidates.forEach(({ position }, index) => {
      if (index === selected) return;
      const point = screen(position);
      if (point.x < -10 || point.x > width + 10 || point.y < -10 || point.y > height + 10) return;
      if (visibleMarkers.some((other) => Math.hypot(point.x - other.x, point.y - other.y) < 23)) return;
      visibleMarkers.push({ ...point, index });
      marker(point.x, point.y, String(index + 1), "#192b40");
    });
    if (selectedPoint) marker(selectedPoint.x, selectedPoint.y, String(selected + 1), "#246052");

    const ruler = 2 ** Math.max(0, Math.floor(Math.log2(100 / scale())));
    scaleLabel.textContent = `${number.format(ruler)} blocks`;
    scaleLabel.style.setProperty("--ruler-width", `${ruler * scale()}px`);
    zoomIn.disabled = zoom >= maxZoom();
    zoomOut.disabled = zoom <= minZoom();
  }

  function marker(x: number, y: number, text: string, color: string) {
    context.fillStyle = color;
    context.strokeStyle = "#fff";
    context.lineWidth = 2;
    context.beginPath();
    context.arc(x, y, 10, 0, Math.PI * 2);
    context.fill();
    context.stroke();
    context.font = "700 10px system-ui";
    context.fillStyle = "#fff";
    context.textAlign = "center";
    context.textBaseline = "middle";
    context.fillText(text, x, y);
  }

  function drawAxes(width: number, height: number) {
    const interval = 2 ** Math.max(4, Math.ceil(Math.log2(85 / scale())));
    const start = world(0, 0);
    const end = world(width, height);
    context.font = "11px system-ui";
    context.textBaseline = "middle";
    context.textAlign = "left";

    function badge(text: string, x: number, y: number) {
      const labelWidth = context.measureText(text).width + 10;
      context.fillStyle = "#203040e8";
      context.fillRect(x, y, labelWidth, 17);
      context.fillStyle = "#f3f5f8";
      context.fillText(text, x + 5, y + 8.5);
    }

    for (let x = Math.ceil(start.x / interval) * interval; x < end.x; x += interval) {
      const p = screen({ x, z: 0 }).x;
      if (p < 42 || p > width - 63) continue;
      context.fillStyle = "#263d522a";
      context.fillRect(Math.floor(p), 0, 1, height);
      badge(number.format(x), p + 2, 4);
    }
    for (let z = Math.ceil(start.z / interval) * interval; z < end.z; z += interval) {
      const p = screen({ x: 0, z }).y;
      if (p < 22 || p > height - 19) continue;
      context.fillStyle = "#263d522a";
      context.fillRect(0, Math.floor(p), width, 1);
      badge(number.format(z), 4, p + 2);
    }
    badge("X →", 4, 4);
    badge("Z ↓", 4, height - 21);
    badge("N ↑", width - 39, 4);
  }

  function fit() {
    if (!grid) return;
    zoom = 1;
    center = { x: leftEdge() + extent() / 2, z: topEdge() + extent() / 2 };
    draw();
  }

  function zoomBy(factor: number, x = canvas.clientWidth / 2, y = canvas.clientHeight / 2) {
    if (!grid || !scale()) return;
    const anchor = world(x, y);
    const next = Math.min(maxZoom(), Math.max(minZoom(), zoom * factor));
    if (next === zoom) return;
    zoom = next;
    const moved = world(x, y);
    center.x += anchor.x - moved.x;
    center.z += anchor.z - moved.z;
    clampCenter();
    draw();
  }

  canvas.addEventListener("wheel", (event) => {
    if (!grid) return;
    event.preventDefault();
    zoomBy(Math.exp(-Math.max(-120, Math.min(120, event.deltaY)) * 0.003), event.offsetX, event.offsetY);
  }, { passive: false });

  canvas.addEventListener("pointerdown", (event) => {
    if (!grid || event.button !== 0 || pointer) return;
    pointer = { id: event.pointerId, x: event.offsetX, y: event.offsetY, travel: 0 };
    canvas.setPointerCapture(event.pointerId);
    canvas.classList.add("dragging");
  });
  canvas.addEventListener("pointermove", (event) => {
    if (!grid || !scale()) return;
    if (pointer?.id === event.pointerId) {
      const dx = event.offsetX - pointer.x;
      const dy = event.offsetY - pointer.y;
      pointer.travel += Math.hypot(dx, dy);
      pointer.x = event.offsetX;
      pointer.y = event.offsetY;
      if (pointer.travel > 3) {
        center.x -= dx / scale();
        center.z -= dy / scale();
        clampCenter();
        scheduleDraw();
      }
    }
    const point = world(event.offsetX, event.offsetY);
    coordinates.textContent = `X ${number.format(Math.round(point.x))} · Z ${number.format(Math.round(point.z))} · ${sampleAt(point)}`;
  });
  canvas.addEventListener("pointerup", (event) => {
    if (pointer?.id !== event.pointerId) return;
    if (pointer.travel <= 3) {
      let best = 14;
      let index = -1;
      for (const point of visibleMarkers) {
        const distance = Math.hypot(point.x - event.offsetX, point.y - event.offsetY);
        if (distance < best) { best = distance; index = point.index; }
      }
      if (index >= 0) select(index);
    }
    pointer = undefined;
    canvas.classList.remove("dragging");
  });
  canvas.addEventListener("lostpointercapture", () => {
    pointer = undefined;
    canvas.classList.remove("dragging");
  });

  canvas.addEventListener("keydown", (event) => {
    if (!grid || !scale()) return;
    const step = 60 / scale();
    switch (event.key) {
      case "+": case "=": zoomBy(1.35); break;
      case "-": zoomBy(1 / 1.35); break;
      case "Home": fit(); break;
      case "ArrowLeft": center.x -= step; break;
      case "ArrowRight": center.x += step; break;
      case "ArrowUp": center.z -= step; break;
      case "ArrowDown": center.z += step; break;
      default: return;
    }
    event.preventDefault();
    clampCenter();
    draw();
  });

  zoomIn.addEventListener("click", () => zoomBy(1.35));
  zoomOut.addEventListener("click", () => zoomBy(1 / 1.35));
  document.getElementById("map-fit")?.addEventListener("click", fit);
  highlight.addEventListener("change", () => {
    if (grid) paintRaster(raster, grid);
    draw();
  });
  document.getElementById("map-world")?.addEventListener("click", () => {
    if (!grid) return;
    center = { x: 0, z: 0 };
    zoom = minZoom();
    draw();
  });
  goTo.addEventListener("submit", (event) => {
    event.preventDefault();
    if (!grid) return;
    const fields = new FormData(goTo);
    center = { x: Number(fields.get("x")), z: Number(fields.get("z")) };
    clampCenter();
    zoom = 1;
    coordinates.textContent = `Centered at X ${number.format(center.x)} · Z ${number.format(center.z)}`;
    draw();
  });
  new ResizeObserver(draw).observe(canvas);

  return {
    show(seed: string, version: string, data: BiomeMap, markers: MapCandidate[], clue: number, second: number | null, onSelect: (index: number) => void) {
      generation++;
      cache.clear();
      pending.clear();
      failed.clear();
      mapSeed = seed;
      mapVersion = version;
      mapDimension = data.dimension ?? "overworld";
      grid = data;
      candidates = markers;
      primary = clue;
      nearby = second;
      select = onSelect;
      selected = -1;
      highlight.checked = true;
      coordinates.textContent = "Scroll to zoom · Drag to pan";
      paintRaster(raster, data);
      const x = goTo.elements.namedItem("x") as HTMLInputElement;
      const z = goTo.elements.namedItem("z") as HTMLInputElement;
      x.value = String(Math.round(data.origin.x + (data.size - 1) * data.step / 2));
      z.value = String(Math.round(data.origin.z + (data.size - 1) * data.step / 2));
      fit();
    },
    currentCenter: () => ({ x: Math.round(center.x), z: Math.round(center.z) }),
    reset() {
      generation++;
      cache.clear();
      pending.clear();
      failed.clear();
      grid = undefined;
    },
    selectMarker(index: number, centerOnMarker = false) {
      selected = index;
      const candidate = candidates[index];
      if (centerOnMarker && candidate) {
        const { position, nearbyPosition } = candidate;
        center = { ...position };
        zoom = Math.max(zoom, 1);
        if (nearbyPosition && grid && fitPixels() > 0) {
          center = { x: (position.x + nearbyPosition.x) / 2, z: (position.z + nearbyPosition.z) / 2 };
          const separation = Math.hypot(nearbyPosition.x - position.x, nearbyPosition.z - position.z);
          if (separation > 0) {
            const fitScale = fitPixels() / extent();
            const zoomToSeparate = 34 / separation / fitScale;
            const zoomToFit = fitPixels() * 0.65 / separation / fitScale;
            zoom = Math.min(maxZoom(), zoomToFit, Math.max(zoom, zoomToSeparate));
          }
        }
        clampCenter();
      }
      draw();
    },
  };
}

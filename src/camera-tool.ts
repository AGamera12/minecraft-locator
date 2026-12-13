import { detectPatch } from "./patch-detector";
import { Channel, invoke } from "@tauri-apps/api/core";
import { groundProjection, recoverCamera, worldCamera } from "./camera-geometry";
import type { Pixel } from "./camera-geometry";
import { intensity, pixelIndex, samplePatch, suggestVariant } from "./camera-texture";
import { snapPatchCorners } from "./camera-corners";
import { alignTextureGrid } from "./camera-grid-fit";

interface Anchor {
  x: number;
  y: number;
  z: number;
  turns: number;
  matchedBlocks: number;
}
interface AnchorSearch {
  candidates: Anchor[];
  totalMatches: number;
  checkedPositions: number;
  observations: number;
}

interface QuadrantProgress {
  candidates: Anchor[];
  totalMatches: number;
  checkedPositions: number;
  coveredDistance: number;
  cancelled: boolean;
}

const PATCH_PIXELS = 16;
const variantLabel = (variant: number) => `${(variant % 4) * 90}°${variant >= 4 ? " mirrored" : ""}`;
const SAMPLE_ROTATIONS = [2, 0, 3, 1, 3, 0, 1, 0, 0, 1, 0, 2, 0, 2, 0, 3, 0, 3, 3, 2, 0, 0, 2, 1];
const CORNER_NAMES = ["upper left", "upper right", "lower right", "lower left"];
const DIRECTIONS = ["east", "south", "west", "north"];

async function loadPicture(file: File, maxSide: number) {
  const url = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const scale = Math.min(1, maxSide / Math.max(image.naturalWidth, image.naturalHeight));
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(image.naturalWidth * scale);
    canvas.height = Math.round(image.naturalHeight * scale);
    canvas.getContext("2d")!.drawImage(image, 0, 0, canvas.width, canvas.height);
    return canvas;
  } finally {
    URL.revokeObjectURL(url);
  }
}

function syntheticPicture() {
  const canvas = document.createElement("canvas");
  canvas.width = 920;
  canvas.height = 640;
  const context = canvas.getContext("2d")!;
  const tilt = 28 * Math.PI / 180;
  const focal = canvas.height / (2 * Math.tan(70 * Math.PI / 360));
  const project = (u: number, v: number): Pixel => {
    const depth = 5.1 * Math.sin(tilt) - (v - 10.4) * Math.cos(tilt);
    const y = 5.1 * Math.cos(tilt) + (v - 10.4) * Math.sin(tilt);
    return { x: 460 + focal * (u - 3.35) / depth, y: 320 + focal * y / depth };
  };

  context.fillStyle = "#26384b";
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.fillStyle = "#bacbd8";
  context.font = "22px system-ui";
  context.fillText("Synthetic camera example", 24, 40);
  for (let row = 0; row < 4; row++) {
    for (let col = 0; col < 6; col++) {
      const corners = [project(col, row), project(col + 1, row), project(col + 1, row + 1), project(col, row + 1)];
      context.beginPath();
      corners.forEach(({ x, y }, i) => { if (i) context.lineTo(x, y); else context.moveTo(x, y); });
      context.closePath();
      context.fillStyle = (col + row) % 2 ? "#998057" : "#b39a69";
      context.fill();
      context.strokeStyle = "#463b27";
      context.stroke();
      const p = project(col + 0.5, row + 0.54);
      context.save();
      context.translate(p.x, p.y);
      context.rotate(SAMPLE_ROTATIONS[row * 6 + col] * Math.PI / 2);
      context.fillStyle = "#fff2cc";
      context.beginPath();
      context.moveTo(0, -9);
      context.lineTo(7, 5);
      context.lineTo(-7, 5);
      context.closePath();
      context.fill();
      context.restore();
    }
  }
  return { canvas, corners: [project(0, 0), project(6, 0), project(6, 4), project(0, 4)] };
}

export function setupCameraTool() {
  const form = document.querySelector<HTMLFormElement>("#camera-form")!;
  const input = document.querySelector<HTMLInputElement>("#camera-image")!;
  const template = document.querySelector<HTMLSelectElement>("#camera-template")!;
  const templateNote = document.getElementById("camera-template-note")!;
  const snapToggle = document.querySelector<HTMLInputElement>("#camera-auto-snap")!;
  const snap = document.querySelector<HTMLButtonElement>("#camera-snap")!;
  const referenceInput = document.querySelector<HTMLInputElement>("#camera-reference")!;
  const referencePreview = document.getElementById("camera-reference-preview")!;
  const suggestionControls = document.getElementById("camera-suggestion-controls")!;
  const suggestionNote = document.getElementById("camera-suggestion-note")!;
  const suggest = document.querySelector<HTMLButtonElement>("#camera-suggest")!;
  const tools = document.getElementById("camera-image-tools")!;
  const preview = document.querySelector<HTMLCanvasElement>("#camera-preview")!;
  const cornerStatus = document.getElementById("camera-corner-status")!;
  const undo = document.querySelector<HTMLButtonElement>("#camera-undo")!;
  const markings = document.getElementById("camera-markings")!;
  const grid = document.getElementById("camera-grid")!;
  const readingCount = document.getElementById("camera-reading-count")!;
  const status = document.getElementById("camera-status")!;
  const results = document.getElementById("camera-results")!;
  const list = document.getElementById("camera-candidates")!;
  const find = document.querySelector<HTMLButtonElement>("#camera-find")!;

  const quadrantOptions = document.getElementById("camera-quadrant-options")!;
  const quadrantInputs = [...form.querySelectorAll<HTMLInputElement>('[name="quadrant"]')];
  const inner = document.querySelector<HTMLButtonElement>("#camera-inner")!;
  const cancel = document.querySelector<HTMLButtonElement>("#camera-cancel")!;
  let innerOnly = false;
  let quadrantRunning = false;

  let image: HTMLCanvasElement | undefined;
  let points: Pixel[] = [];
  let source: ImageData | undefined;
  let dragging: { pointerId: number; index: number } | undefined;
  let rotations: (number | null)[] = [];
  let suggestionIndexes = new Set<number>();
  let patterns: Float32Array[][] = [];
  let reference: Float32Array | undefined;
  let revision = 0;
  let imageLoad = 0;
  let referenceLoad = 0;
  let sample = false;

  const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement | HTMLSelectElement;
  const value = (name: string) => field(name).value;
  const isDeepslate = () => template.value === "deepslate" || template.value === "bedrock";
  const dimensions = () => ({ cols: Number(value("cols")), rows: Number(value("rows")) });

  const isQuadrant = () => value("camera-scope") === "quadrants";

  function refreshScope() {
    quadrantOptions.hidden = !isQuadrant();
    for (const label of form.querySelectorAll<HTMLElement>(".camera-local-field")) {
      label.hidden = isQuadrant();
      label.querySelector("input")!.disabled = isQuadrant();
    }
    cancel.hidden = !quadrantRunning;
  }

  function invalidate() {
    revision++;
    status.textContent = "";
    results.hidden = true;
    find.disabled = quadrantRunning;
  }

  function drawPreview() {
    tools.hidden = !image;
    undo.disabled = points.length === 0;
    snap.disabled = points.length !== 4;
    refreshScope();
    cornerStatus.textContent = points.length === 4 ? "Four corners marked. Drag a handle to adjust it." : `Click the ${CORNER_NAMES[points.length]} corner.`;
    if (!image) return;
    if (preview.width !== image.width || preview.height !== image.height) {
      preview.width = image.width;
      preview.height = image.height;
    }
    const context = preview.getContext("2d")!;
    context.drawImage(image, 0, 0);
    context.strokeStyle = "#83e1c0";
    context.lineWidth = Math.max(2, image.width / 450);
    context.beginPath();
    points.forEach(({ x, y }, index) => {
      if (index) context.lineTo(x, y);
      else context.moveTo(x, y);
    });
    if (points.length === 4) context.closePath();
    context.stroke();
    for (const [index, { x, y }] of points.entries()) {
      context.fillStyle = "#152634";
      context.beginPath();
      context.arc(x, y, Math.max(9, image.width / 85), 0, Math.PI * 2);
      context.fill();
      context.font = `bold ${Math.max(11, image.width / 75)}px system-ui`;
      context.textAlign = "center";
      context.textBaseline = "middle";
      context.fillStyle = "#fff";
      context.fillText(String(index + 1), x, y);
    }
  }

  function renderMarkings() {
    grid.replaceChildren();
    patterns = [];
    suggest.disabled = true;
    suggestionControls.hidden = !reference;
    inner.setAttribute("aria-pressed", String(innerOnly));
    inner.disabled = dimensions().cols < 6 || dimensions().rows < 6;
    markings.hidden = !image || points.length < 4;
    if (!image || markings.hidden) return;
    const { cols, rows } = dimensions();
    if (!Number.isInteger(cols) || !Number.isInteger(rows) || cols < 2 || rows < 2 || cols > 12 || rows > 12) {
      readingCount.textContent = "Enter 2 to 12 whole blocks in each direction.";
      return;
    }
    let project;
    try {
      project = groundProjection(cols, rows, points);
    } catch (error) {
      readingCount.textContent = (error as Error).message;
      return;
    }
    const patchImage = source ??= image.getContext("2d")!.getImageData(0, 0, image.width, image.height);
    const tile = PATCH_PIXELS;
    if (rotations.length !== cols * rows) rotations = Array(cols * rows).fill(null);
    grid.style.setProperty("--camera-columns", String(cols));
    for (let index = 0; index < rotations.length; index++) {
      const col = index % cols;
      const row = Math.floor(index / cols);
      const cell = document.createElement("div");
      cell.className = "camera-cell";
      const rectified = document.createElement("canvas");
      rectified.width = tile;
      rectified.height = tile;
      const context = rectified.getContext("2d")!;
      const pixels = context.createImageData(tile, tile);
      for (let y = 0; y < tile; y++) {
        for (let x = 0; x < tile; x++) {
          const pixel = project(col + (x + 0.5) / tile, row + (y + 0.5) / tile);
          const from = pixelIndex(patchImage, pixel.x, pixel.y);
          const to = (y * tile + x) * 4;
          for (let color = 0; color < 4; color++) pixels.data[to + color] = patchImage.data[from + color];
        }
      }
      context.putImageData(pixels, 0, 0);
      patterns.push(samplePatch(patchImage, project, col, row, tile));
      const picker = document.createElement("select");
      picker.setAttribute("aria-label", `Rotation for row ${row + 1}, column ${col + 1}`);
      picker.add(new Option("—", ""));
      for (let variant = 0; variant < (isDeepslate() ? 8 : 4); variant++) {
        picker.add(new Option(variantLabel(variant), String(variant)));
      }
      const updateLabel = () => {
        const rotation = rotations[index];
        picker.value = rotation === null ? "" : String(rotation);
        cell.classList.toggle("marked", rotation !== null);
        cell.classList.toggle("suggested", suggestionIndexes.has(index));
        picker.title = suggestionIndexes.has(index) ? "Suggested rotation. Choose a value to correct it." : "";
      };
      cell.append(rectified, picker);
      picker.addEventListener("change", () => {
        invalidate();
        suggestionIndexes.delete(index);
        rotations[index] = picker.value === "" ? null : Number(picker.value);
        updateLabel();
        updateCount();
      });
      updateLabel();
      grid.append(cell);
    }
    suggest.disabled = false;
    updateCount();
  }

  function updateCount() {
    const count = rotations.filter((rotation) => rotation !== null).length;
    const minimum = value("mismatches") === "1" ? 12 : 10;
    readingCount.textContent = `${count} marked · at least ${minimum} needed`;
  }

  function reset() {
    if (quadrantRunning) void invoke("cancel_camera_quadrants").catch(() => undefined);
    invalidate();
    imageLoad++;
    referenceLoad++;
    form.reset();
    image = undefined;
    source = undefined;
    dragging = undefined;
    points = [];
    innerOnly = false;
    rotations = [];
    suggestionIndexes.clear();
    reference = undefined;
    suggestionNote.textContent = "";
    templateNote.textContent = "";
    sample = false;
    referencePreview.replaceChildren();
    referencePreview.hidden = true;
    drawPreview();
    renderMarkings();
  }

  function propose() {
    if (!image || sample) return;
    const raster = source ??= image.getContext("2d")!.getImageData(0,0,image.width,image.height);
    const patch = detectPatch(raster);
    if (!patch) {
      cornerStatus.textContent = "No clear flat patch. Mark the corners manually.";
      return;
    }
    points = patch.points;
    template.value = patch.material;
    referenceInput.value = "";
    rotations = [];
    reference = undefined;
    invalidate();
    drawPreview();
    renderMarkings();
    cornerStatus.textContent = `Possible ${patch.material}. Check the material, outline and block counts before searching.`;
    void loadReference();
  }
  document.getElementById("camera-detect")!.addEventListener("click", propose);
  input.addEventListener("change", () => void openFile(input.files?.[0]));
  async function openFile(file?: File) {
    if (!file) return;
    const run = ++imageLoad;
    invalidate();
    image = undefined;
    source = undefined;
    dragging = undefined;
    points = [];
    innerOnly = false;
    rotations = [];
    suggestionIndexes.clear();
    suggestionNote.textContent = "";
    sample = false;
    drawPreview();
    renderMarkings();
    status.textContent = "Opening screenshot…";
    try {
      const picture = await loadPicture(file, 2560);
      if (imageLoad !== run) return;
      image = picture;
      status.textContent = "";
      drawPreview();
      propose();
    } catch {
      if (imageLoad === run) status.textContent = "Could not open that screenshot. Choose a PNG or JPEG.";
    }
  }

  function clearSuggestions() {
    for (const index of suggestionIndexes) rotations[index] = null;
    suggestionIndexes.clear();
    suggestionNote.textContent = "";
  }

  function applySuggestions(report = true) {
    if (!reference || patterns.length !== rotations.length || !patterns.length) return;
    let added = 0;
    for (const [index, pattern] of patterns.entries()) {
      if (rotations[index] !== null) continue;
      const { cols, rows } = dimensions();
      const col = index % cols;
      const row = Math.floor(index / cols);
      if (innerOnly && (col === 0 || row === 0 || col === cols - 1 || row === rows - 1)) continue;
      const guess = suggestVariant(pattern, reference, PATCH_PIXELS, isDeepslate());
      if (guess === null) continue;
      rotations[index] = guess;
      suggestionIndexes.add(index);
      added++;
    }
    if (added) {
      invalidate();
      renderMarkings();
    }
    if (report || added) {
      suggestionNote.textContent = added
        ? `${added} suggestions added. Review the highlighted cells before searching.`
        : "No new clear matches. Use the menus to mark more cells.";
    }
  }

  function setReference(texture: HTMLCanvasElement) {
    const guide = document.createElement("canvas");
    guide.width = guide.height = PATCH_PIXELS;
    const guideContext = guide.getContext("2d")!;
    guideContext.imageSmoothingEnabled = false;
    guideContext.drawImage(texture, 0, 0, PATCH_PIXELS, PATCH_PIXELS);
    reference = intensity(guideContext.getImageData(0, 0, PATCH_PIXELS, PATCH_PIXELS));
    referencePreview.replaceChildren();
    for (let variant = 0; variant < (isDeepslate() ? 8 : 4); variant++) {
      const tile = document.createElement("canvas");
      tile.width = tile.height = 44;
      const context = tile.getContext("2d")!;
      context.imageSmoothingEnabled = false;
      context.translate(22, 22);
      context.rotate((variant % 4) * Math.PI / 2);
      if (variant >= 4) context.scale(-1, 1);
      context.drawImage(texture, -22, -22, 44, 44);
      const figure = document.createElement("figure");
      const caption = document.createElement("figcaption");
      caption.textContent = variantLabel(variant);
      figure.append(tile, caption);
      referencePreview.append(figure);
    }
    referencePreview.hidden = false;
    suggestionControls.hidden = false;
    applySuggestions(false);
  }

  async function loadReference(file?: File) {
    const run = ++referenceLoad;
    const block = template.value;
    clearSuggestions();
    invalidate();
    reference = undefined;
    referencePreview.replaceChildren();
    referencePreview.hidden = true;
    suggestionControls.hidden = true;
    renderMarkings();
    templateNote.textContent = "";
    if (!file && block === "custom") {
      templateNote.textContent = "Choose a raw PNG for this block.";
      return;
    }
    templateNote.textContent = "Loading reference texture…";
    try {
      if (!file) {
        const bytes = await invoke<number[]>("read_camera_template", { block });
        file = new File([new Uint8Array(bytes)], `${block}.png`, { type: "image/png" });
      }
      const texture = await loadPicture(file, 64);
      if (referenceLoad !== run) return;
      setReference(texture);
      templateNote.textContent = `Using ${file.name}.${template.value === "deepslate" ? " Use only the tops of upright deepslate blocks." : ""}`;
    } catch (error) {
      if (referenceLoad === run) {
        templateNote.textContent = error instanceof Error ? "Could not open that reference texture." : String(error);
      }
    }
  }

  template.addEventListener("change", () => {
    rotations = [];
    referenceInput.value = "";
    void loadReference();
  });
  referenceInput.addEventListener("change", () => {
    const file = referenceInput.files?.[0];
    if (file) void loadReference(file);
  });
  suggest.addEventListener("click", () => applySuggestions());

  function pointerPoint(event: PointerEvent): Pixel {
    const bounds = preview.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(preview.width - 1, (event.clientX - bounds.left) * preview.width / bounds.width)),
      y: Math.max(0, Math.min(preview.height - 1, (event.clientY - bounds.top) * preview.height / bounds.height)),
    };
  }

  function finishCorners(refine: boolean, fitTexture = false) {
    if (image && points.length === 4 && refine) {
      const raster = source ??= image.getContext("2d")!.getImageData(0, 0, image.width, image.height);
      const adjusted = snapPatchCorners(raster, points, Math.min(20, Math.max(6, image.width / 105)));
      try {
        const { cols, rows } = dimensions();
        groundProjection(cols, rows, adjusted);
        points = fitTexture && reference && !isDeepslate()
          ? alignTextureGrid(raster, cols, rows, adjusted, reference)
          : adjusted;
      } catch {
        // Keep the original clicks if snapping would create an invalid outline.
      }
    }
    clearSuggestions();
    invalidate();
    drawPreview();
    renderMarkings();
    if (points.length !== 4 || sample) return;
    if (reference) applySuggestions(false);
    else if (!templateNote.textContent) void loadReference();
  }

  preview.addEventListener("pointerdown", (event) => {
    if (!image || dragging || event.button !== 0) return;
    const point = pointerPoint(event);
    const hitRadius = 16 * preview.width / preview.getBoundingClientRect().width;
    const index = points.findIndex((corner) => Math.hypot(corner.x - point.x, corner.y - point.y) < hitRadius);
    if (index >= 0) {
      dragging = { index, pointerId: event.pointerId };
      preview.setPointerCapture(event.pointerId);
      return;
    }
    if (points.length < 4) {
      points.push(point);
      finishCorners(snapToggle.checked);
    }
  });
  preview.addEventListener("pointermove", (event) => {
    if (!dragging || dragging.pointerId !== event.pointerId) return;
    points[dragging.index] = pointerPoint(event);
    drawPreview();
  });
  preview.addEventListener("lostpointercapture", () => {
    if (!dragging) return;
    dragging = undefined;
    finishCorners(false);
  });
  snap.addEventListener("click", () => finishCorners(true, true));
  undo.addEventListener("click", () => {
    points.pop();
    rotations = [];
    finishCorners(false);
  });
  inner.addEventListener("click", () => {
    innerOnly = !innerOnly;
    inner.setAttribute("aria-pressed", String(innerOnly));
    clearSuggestions();
    if (innerOnly) {
      const { cols, rows } = dimensions();
      rotations = rotations.map((value, i) => {
        const col = i % cols;
        const row = Math.floor(i / cols);
        return (col === 0 || row === 0 || col === cols - 1 || row === rows - 1) ? null : value;
      });
      finishCorners(true, true);
      return;
    }
    invalidate();
    renderMarkings();
    applySuggestions(false);
  });
  document.getElementById("camera-select-all")!.addEventListener("click", () => {
    const checked = quadrantInputs.some((input) => !input.checked);
    quadrantInputs.forEach((input) => { input.checked = checked; });
    invalidate();
  });
  cancel.addEventListener("click", () => {
    cancel.disabled = true;
    status.textContent = "Stopping search…";
    void invoke("cancel_camera_quadrants").catch((error) => { status.textContent = String(error); });
  });
  field("camera-scope").addEventListener("change", refreshScope);

  form.addEventListener("input", (event) => {
    if (event.target === input || event.target === referenceInput || event.target === template || event.target === snapToggle || grid.contains(event.target as Node)) return;
    invalidate();
    if (event.target === field("cols") || event.target === field("rows")) {
      innerOnly = false;
      drawPreview();
      rotations = [];
      suggestionIndexes.clear();
      suggestionNote.textContent = "";
      renderMarkings();
      applySuggestions(false);
    } else if (event.target === field("mismatches")) {
      updateCount();
    }
  });

  document.getElementById("camera-example")!.addEventListener("click", () => {
    reset();
    const example = syntheticPicture();
    image = example.canvas;
    points = example.corners;
    rotations = [...SAMPLE_ROTATIONS];
    sample = true;
    field("x").value = "-540";
    field("z").value = "577";
    field("radius").value = "8";
    field("min-y").value = "65";
    field("max-y").value = "69";
    drawPreview();
    renderMarkings();
    status.textContent = "Sample ready. Click Find camera candidates.";
  });

  function showCandidates(candidates: Anchor[], pose: ReturnType<typeof recoverCamera>, marked: number) {
    list.replaceChildren();
    for (const anchor of candidates) {
      const estimated = worldCamera(anchor, pose);
      const item = document.createElement("li");
      const coordinates = document.createElement("strong");
      coordinates.textContent = `X ${estimated.x.toFixed(2)} · Y ${estimated.y.toFixed(2)} · Z ${estimated.z.toFixed(2)}`;
      const details = document.createElement("small");
      details.textContent = `${anchor.matchedBlocks}/${marked} marked rotations match · first patch block ${anchor.x}, ${anchor.y}, ${anchor.z} · upper edge faces ${DIRECTIONS[anchor.turns]}`;
      item.append(coordinates, details);
      list.append(item);
    }
    results.hidden = candidates.length === 0;
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (quadrantRunning) return;
    invalidate();
    const run = revision;
    const quadrant = isQuadrant();
    try {
      const { cols, rows } = dimensions();
      if (!image) throw new Error("Open a screenshot or try the sample first.");
      const pose = recoverCamera(cols, rows, points, image.width, image.height, Number(value("fov")));
      const observations = rotations.flatMap((rotation, index) => rotation === null ? [] : [{
        col: index % cols, row: Math.floor(index / cols), rotation,
      }]);
      const camera = {
        centerX: Number(value("x")), centerZ: Number(value("z")), radius: Number(value("radius")),
        minY: Number(value("min-y")), maxY: Number(value("max-y")),
        orientation: value("orientation") === "" ? null : Number(value("orientation")),
        allowedMismatches: Number(value("mismatches")), rule: value("rule"), deepslate: isDeepslate(), observations,
      };
      find.disabled = true;
      if (quadrant) {
        const quadrants = quadrantInputs.reduce((mask, input) => mask | (input.checked ? Number(input.value) : 0), 0);
        if (!quadrants) throw new Error("Select at least one quadrant.");
        quadrantRunning = true;
        cancel.disabled = false;
        refreshScope();
        status.textContent = "Searching outwards from the origin…";
        const progress = new Channel<QuadrantProgress>();
        let mostRecent = 0;
        const showProgress = (update: QuadrantProgress, finished: boolean) => {
          if (run !== revision || update.checkedPositions < mostRecent) return;
          mostRecent = update.checkedPositions;
          const state = finished
            ? update.cancelled ? "Search stopped. Matches are from the scanned area." : "Quadrant search complete."
            : cancel.disabled ? "Stopping search…" : "Searching outwards…";
          const coverage = update.coveredDistance > 0
            ? ` · within ${update.coveredDistance.toLocaleString()} blocks on each axis fully scanned` : "";
          status.textContent = `${state} ${update.totalMatches.toLocaleString()} matches · ${update.checkedPositions.toLocaleString()} checks${coverage}`;
          showCandidates(update.candidates, pose, observations.length);
        };
        progress.onmessage = (update) => { if (quadrantRunning) showProgress(update, false); };
        const final = await invoke<QuadrantProgress>("search_camera_quadrants", { request: { camera, quadrants }, progress });
        showProgress(final, true);
      } else {
        status.textContent = "Searching for the texture pattern…";
        const { candidates, totalMatches, checkedPositions, observations: marked } =
          await invoke<AnchorSearch>("search_camera_anchors", { request: camera });
        if (run !== revision) return;
        if (!candidates.length) {
          status.textContent = `No matches in ${checkedPositions.toLocaleString()} positions and orientations. Check the texture markings, floor Y, and search bounds.`;
          return;
        }
        status.textContent = `${totalMatches.toLocaleString()} possible ${totalMatches === 1 ? "match" : "matches"} in ${checkedPositions.toLocaleString()} checks · corner fit error ${pose.error.toFixed(1)} px${sample ? " · synthetic sample" : ""}`;
        showCandidates(candidates, pose, marked);
        results.scrollIntoView({ block: "nearest" });
      }
    } catch (error) {
      if (run === revision) status.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      if (quadrant) {
        quadrantRunning = false;
        refreshScope();
      }
      if (quadrant || run === revision) find.disabled = false;
    }
  });

  refreshScope();
  function verify(file: File, x: number, z: number, version: string, fov: number) {
    reset();
    field("x").value = String(x);
    field("z").value = String(z);
    field("fov").value = String(fov);
    field("rule").value = version === "1.21.1" ? "java1211" : "java1212_plus";
    void openFile(file);
  }
  return { reset, openFile, verify };
}

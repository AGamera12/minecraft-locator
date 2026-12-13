import { groundProjection } from "./camera-geometry.ts";
import type { Pixel } from "./camera-geometry.ts";
import { intensity, pixelIndex } from "./camera-texture.ts";

type Raster = Pick<ImageData, "data" | "width" | "height">;

const size = 16;

function normalized(values: Float32Array) {
  const mean = values.reduce((total, value) => total + value, 0) / values.length;
  const centered = values.map(value => value - mean);
  const magnitude = Math.sqrt(centered.reduce((sum, value) => sum + value * value, 0));
  return centered.map(value => magnitude > 0 ? value / magnitude : 0);
}

export function alignTextureGrid(image: Raster, cols: number, rows: number, points: readonly Pixel[], reference: Float32Array) {
  const texels: Pixel[] = [];
  for (let y = 2; y < 14; y++) for (let x = 2; x < 14; x++) texels.push({ x, y });
  const targets = Array.from({ length: 4 }, (_, turn) => normalized(Float32Array.from(texels, ({ x, y }) => {
    const [u, v] = [[x, y], [y, 15 - x], [15 - x, 15 - y], [15 - y, x]][turn];
    return reference[v * size + u];
  })));
  const luminance = intensity(image);
  const cells: Pixel[] = [];
  for (let y = 1; y < rows - 1; y++) for (let x = 1; x < cols - 1; x++) cells.push({ x, y });
  if (cells.length < 4) return [...points];

  const score = (corners: Pixel[]) => {
    let project;
    try { project = groundProjection(cols, rows, corners); } catch { return -Infinity; }
    let sum = 0;
    for (const cell of cells) {
      const observed = normalized(Float32Array.from(texels, ({ x, y }) => {
        const p = project(cell.x + (x + 0.5) / size, cell.y + (y + 0.5) / size);
        return luminance[pixelIndex(image, p.x, p.y) / 4];
      }));
      let best = 0;
      for (const target of targets) {
        best = Math.max(best, observed.reduce((n, value, i) => n + value * target[i], 0));
      }
      sum += Math.max(0.2, Math.min(0.98, best));
    }
    return sum;
  };

  let current = points.map(p => ({ ...p }));
  let best = score(current);
  const scale = Math.max(0.6, image.width / 1920);
  for (const step of [2, 1, 0.5, 0.25]) {
    for (let round = 0; round < 8; round++) {
      let moved = false;
      for (let i = 0; i < 4; i++) {
        for (const axis of ["x", "y"] as const) {
          for (const sign of [-1, 1]) {
            const trial = current.map(p => ({ ...p }));
            trial[i][axis] += step * scale * sign;
            if (Math.hypot(trial[i].x - points[i].x, trial[i].y - points[i].y) > 14 * scale) continue;
            const candidate = score(trial);
            if (candidate > best + 0.00001) {
              current = trial;
              best = candidate;
              moved = true;
            }
          }
        }
      }
      if (!moved) break;
    }
  }
  return current;
}

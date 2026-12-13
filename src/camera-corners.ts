import type { Pixel } from "./camera-geometry";
import { pixelIndex } from "./camera-texture.ts";

type Raster = Pick<ImageData, "data" | "width" | "height">;
type Line = [Pixel, Pixel];

export function snapPatchCorners(image: Raster, points: readonly Pixel[], radius: number): Pixel[] {
  if (points.length !== 4 || radius < 2) return [...points];
  const lines = points.map((start, i) => snapEdge(image, start, points[(i + 1) % 4], radius));
  const snapped = points.map((point, i) => {
    const candidate = intersect(lines[(i + 3) % 4], lines[i]);
    if (!candidate || candidate.x < 0 || candidate.y < 0 || candidate.x >= image.width ||
        candidate.y >= image.height || Math.hypot(candidate.x - point.x, candidate.y - point.y) > radius * 1.45) {
      return point;
    }
    return candidate;
  });
  return snapped;
}

function snapEdge(image: Raster, start: Pixel, end: Pixel, radius: number): Line {
  const length = Math.hypot(end.x - start.x, end.y - start.y);
  if (length < radius * 4) return [start, end];
  const normal = { x: -(end.y - start.y) / length, y: (end.x - start.x) / length };
  const thickness = Math.max(1.5, radius / 5);
  const score = (a: number, b: number) => {
    let red = 0, green = 0, blue = 0;
    const count = 32;
    for (let i = 0; i < count; i++) {
      const t = 0.10 + 0.80 * (i + 0.5) / count;
      const offset = (1 - t) * a + t * b;
      const x = (1 - t) * start.x + t * end.x + normal.x * offset;
      const y = (1 - t) * start.y + t * end.y + normal.y * offset;
      const inside = pixelIndex(image, x + normal.x * thickness, y + normal.y * thickness);
      const outside = pixelIndex(image, x - normal.x * thickness, y - normal.y * thickness);
      red += image.data[inside] - image.data[outside];
      green += image.data[inside + 1] - image.data[outside + 1];
      blue += image.data[inside + 2] - image.data[outside + 2];
    }
    // A continuous boundary has a coherent change in color along its length
    return Math.hypot(red, green, blue) / count - 2 * (Math.abs(a) + Math.abs(b)) / radius;
  };
  const step = Math.max(1, Math.round(radius / 6));
  const baseline = score(0, 0);
  let best = baseline;
  let offsets = [0, 0];
  const endStep = Math.floor(radius / step);
  for (let a = -endStep; a <= endStep; a++) {
    for (let b = -endStep; b <= endStep; b++) {
      const candidate = score(a * step, b * step);
      if (candidate > best) { best = candidate; offsets = [a * step, b * step]; }
    }
  }
  if (best < Math.max(10, baseline + 2)) return [start, end];
  return [
    { x: start.x + normal.x * offsets[0], y: start.y + normal.y * offsets[0] },
    { x: end.x + normal.x * offsets[1], y: end.y + normal.y * offsets[1] },
  ];
}

function intersect([a, b]: Line, [c, d]: Line): Pixel | null {
  const ux = b.x - a.x, uy = b.y - a.y;
  const vx = d.x - c.x, vy = d.y - c.y;
  const det = ux * vy - uy * vx;
  if (Math.abs(det) < 1e-8) return null;
  const t = ((c.x - a.x) * vy - (c.y - a.y) * vx) / det;
  return { x: a.x + t * ux, y: a.y + t * uy };
}

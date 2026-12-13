import type { Pixel } from "./camera-geometry";

export function suggestRotation(source: ArrayLike<number>, reference: ArrayLike<number>, size: number): number | null {
  return suggestVariant([source], reference, size, false);
}

// Values 0–3 are clockwise rotations. Values 4–7 use horizontal mirroring
// before rotating, matching the deepslate model's mirrored top UVs.
export function suggestVariant(
  samples: readonly ArrayLike<number>[], reference: ArrayLike<number>, size: number, mirror: boolean,
): number | null {
  if (size < 5 || reference.length !== size * size) return null;
  const border = Math.max(1, Math.floor(size / 8));
  const indices: number[] = [];
  for (let y = border; y < size - border; y++) {
    for (let x = border; x < size - border; x++) indices.push(y * size + x);
  }
  const normalized = (values: number[]) => {
    const mean = values.reduce((sum, value) => sum + value, 0) / values.length;
    const centered = values.map((value) => value - mean);
    const length = Math.sqrt(centered.reduce((sum, value) => sum + value * value, 0));
    return length * length / values.length < 12 ? null : centered.map((value) => value / length);
  };

  const patterns = samples.filter((sample) => sample.length === reference.length)
    .map((sample) => normalized(indices.map((index) => sample[index])))
    .filter((sample) => sample !== null);
  if (!patterns.length) return null;

  const scores = Array.from({ length: mirror ? 8 : 4 }, (_, variant) => {
    const template = normalized(indices.map((index) => {
      const x = index % size;
      const y = Math.floor(index / size);
      const n = size - 1;
      const [u, v] = [[x, y], [y, n - x], [n - x, n - y], [n - y, x]][variant % 4];
      return reference[v * size + (variant >= 4 ? n - u : u)];
    }));
    let score = -1;
    if (template) {
      for (const pattern of patterns) {
        let correlation = 0;
        for (let i = 0; i < template.length; i++) correlation += template[i] * pattern[i];
        score = Math.max(score, correlation);
      }
    }
    return { score, variant };
  }).sort((a, b) => b.score - a.score);

  return scores[0].score >= 0.72 && scores[0].score - scores[1].score >= 0.14
    ? scores[0].variant : null;
}

type Raster = Pick<ImageData, "data" | "width" | "height">;

export function pixelIndex(image: Raster, x: number, y: number) {
  const sx = Math.min(image.width - 1, Math.max(0, Math.floor(x)));
  const sy = Math.min(image.height - 1, Math.max(0, Math.floor(y)));
  return (sy * image.width + sx) * 4;
}

function luminance(bytes: ArrayLike<number>, index: number) {
  return bytes[index] * 0.2126 + bytes[index + 1] * 0.7152 + bytes[index + 2] * 0.0722;
}

export function intensity(image: Raster) {
  const values = new Float32Array(image.width * image.height);
  for (let i = 0; i < values.length; i++) values[i] = luminance(image.data, i * 4);
  return values;
}

export function samplePatch(
  image: Raster, project: (u: number, v: number) => Pixel, col: number, row: number, size: number,
) {
  const patterns: Float32Array[] = [];
  for (const dy of [0, -0.28, 0.28]) {
    for (const dx of [0, -0.28, 0.28]) {
      const values = new Float32Array(size * size);
      for (let y = 0; y < size; y++) {
        for (let x = 0; x < size; x++) {
          const pixel = project(col + (x + 0.5 + dx) / size, row + (y + 0.5 + dy) / size);
          values[y * size + x] = luminance(image.data, pixelIndex(image, pixel.x, pixel.y));
        }
      }
      patterns.push(values);
    }
  }
  return patterns;
}

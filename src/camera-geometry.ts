export interface Pixel { x: number; y: number }
export interface CameraOffset { u: number; height: number; v: number; error: number }

type Vector = [number, number, number];
type Projection = (u: number, v: number) => Pixel;

const dot = (a: Vector, b: Vector) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const magnitude = (a: Vector) => Math.hypot(...a);
const multiply = (a: Vector, scale: number): Vector => [a[0] * scale, a[1] * scale, a[2] * scale];
const subtract = (a: Vector, b: Vector): Vector => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vector, b: Vector): Vector => [
  a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0],
];

const gridCorners = (cols: number, rows: number) => [[0, 0], [cols, 0], [cols, rows], [0, rows]];

function homography(cols: number, rows: number, points: readonly Pixel[]) {
  if (points.length !== 4) throw new Error("Mark all four ground corners first.");
  const matrix = gridCorners(cols, rows).flatMap(([u, v], i) => {
    const { x, y } = points[i];
    return [
      [u, v, 1, 0, 0, 0, -x * u, -x * v, x],
      [0, 0, 0, u, v, 1, -y * u, -y * v, y],
    ];
  });
  // Solve the eight perspective coefficients with partial pivoting.
  for (let col = 0; col < 8; col++) {
    let best = col;
    for (let row = col + 1; row < 8; row++) {
      if (Math.abs(matrix[row][col]) > Math.abs(matrix[best][col])) best = row;
    }
    if (Math.abs(matrix[best][col]) < 1e-10) {
      throw new Error("The corners are too close or in a line. Choose a larger patch.");
    }
    [matrix[col], matrix[best]] = [matrix[best], matrix[col]];
    const divisor = matrix[col][col];
    for (let j = col; j <= 8; j++) matrix[col][j] /= divisor;
    for (let row = 0; row < 8; row++) {
      if (row === col) continue;
      const factor = matrix[row][col];
      for (let j = col; j <= 8; j++) matrix[row][j] -= factor * matrix[col][j];
    }
  }
  return matrix.map((row) => row[8]);
}

export function groundProjection(cols: number, rows: number, points: readonly Pixel[]): Projection {
  if (!(cols >= 2 && rows >= 2)) throw new Error("Use at least two blocks on each side.");
  if (points.length !== 4) throw new Error("Mark all four ground corners first.");

  const turns = points.map((a, i) => {
    const b = points[(i + 1) % 4];
    const c = points[(i + 2) % 4];
    return (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
  });
  if (turns.some((turn) => turn < 4)) {
    throw new Error("Click four distinct corners clockwise, starting with the upper-left corner.");
  }
  const [a, b, c, d, e, f, g, h] = homography(cols, rows, points);
  if (gridCorners(cols, rows).some(([u, v]) => 1 + g * u + h * v < 1e-6)) {
    throw new Error("Keep all four ground corners on screen.");
  }
  return (u, v) => {
    const depth = 1 + g * u + h * v;
    return { x: (a * u + b * v + c) / depth, y: (d * u + e * v + f) / depth };
  };
}

export function recoverCamera(
  cols: number, rows: number, points: readonly Pixel[], width: number, height: number, verticalFov: number,
): CameraOffset {
  groundProjection(cols, rows, points);
  if (!(verticalFov >= 30 && verticalFov <= 110)) throw new Error("Enter a vertical FOV from 30° to 110°.");
  const focal = height / (2 * Math.tan(verticalFov * Math.PI / 360));
  const normalized = points.map(({ x, y }) => ({ x: (x - width / 2) / focal, y: (y - height / 2) / focal }));
  const [a, b, c, d, e, f, g, h] = homography(cols, rows, normalized);
  const basisU: Vector = [a, d, g];
  const basisV: Vector = [b, e, h];
  const lengthU = magnitude(basisU);
  const lengthV = magnitude(basisV);
  if (Math.min(lengthU, lengthV) < 1e-9) throw new Error("Mark a ground patch with more visible perspective.");
  const uAxis = multiply(basisU, 1 / lengthU);
  const vPerpendicular = subtract(basisV, multiply(uAxis, dot(basisV, uAxis)));
  const vLength = magnitude(vPerpendicular);
  if (vLength < 1e-9) throw new Error("The ground outline is nearly flat. Use a clearer view.");
  const vAxis = multiply(vPerpendicular, 1 / vLength);
  const yAxis = cross(vAxis, uAxis);
  const translation = multiply([c, f, 1], 2 / (lengthU + lengthV));
  const heightAboveGround = -dot(yAxis, translation);

  let squareError = 0;
  gridCorners(cols, rows).forEach(([u, v], i) => {
    const q = translation.map((component, axis) => component + u * uAxis[axis] + v * vAxis[axis]);
    if (q[2] <= 0) throw new Error("One marked corner would be behind the camera. Check the corners and FOV.");
    const dx = focal * q[0] / q[2] + width / 2 - points[i].x;
    const dy = focal * q[1] / q[2] + height / 2 - points[i].y;
    squareError += dx * dx + dy * dy;
  });
  const error = Math.sqrt(squareError / 4);
  if (!Number.isFinite(error) || heightAboveGround <= 0 || error > Math.max(6, height * 0.035)) {
    throw new Error("The corners do not fit the entered FOV and block counts. Check the grid and use an uncropped screenshot.");
  }
  return { u: -dot(uAxis, translation), height: heightAboveGround, v: -dot(vAxis, translation), error };
}

export function worldCamera(anchor: { x: number; y: number; z: number; turns: number }, offset: CameraOffset) {
  // The anchor is the first block. Its center is half a block inward from the marked corner.
  const u = offset.u - 0.5;
  const v = offset.v - 0.5;
  const [x, z] = [[u, v], [-v, u], [-u, -v], [v, -u]][anchor.turns];
  return { x: anchor.x + 0.5 + x, y: anchor.y + 1 + offset.height, z: anchor.z + 0.5 + z };
}

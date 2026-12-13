import test from "node:test";
import assert from "node:assert/strict";
import { groundProjection, recoverCamera, worldCamera } from "../src/camera-geometry.ts";

const width = 920;
const height = 640;
const fov = 70;
const tilt = 28 * Math.PI / 180;
const focal = height / (2 * Math.tan(fov * Math.PI / 360));
const corners = [[0, 0], [6, 0], [6, 4], [0, 4]].map(([u, v]) => {
  const relativeV = v - 10.4;
  const depth = 5.1 * Math.sin(tilt) - relativeV * Math.cos(tilt);
  return {
    x: width / 2 + focal * (u - 3.35) / depth,
    y: height / 2 + focal * (5.1 * Math.cos(tilt) + relativeV * Math.sin(tilt)) / depth,
  };
});

test("recovers the sample eye position, including the rotated block anchor", () => {
  const offset = recoverCamera(6, 4, corners, width, height, fov);
  const position = worldCamera({ x: -538, y: 67, z: 575, turns: 3 }, offset);
  assert.ok(offset.error < 1e-8);
  assert.ok(Math.abs(position.x - (-527.6)) < 1e-8);
  assert.ok(Math.abs(position.y - 73.1) < 1e-8);
  assert.ok(Math.abs(position.z - 572.65) < 1e-8);
});

test("rejects crossed and reversed corner orders", () => {
  assert.throws(() => groundProjection(6, 4, [corners[0], corners[2], corners[1], corners[3]]), /clockwise/);
  assert.throws(() => groundProjection(6, 4, [...corners].reverse()), /clockwise/);
});

test("suggests the right rotated texture while leaving ambiguous textures blank", async () => {
  const { suggestRotation } = await import("../src/camera-texture.ts");
  const size = 16;
  const guide = Array.from({ length: size * size }, (_, i) => (i * i * 7 + i * 17) % 231);
  const turned = Array.from({ length: size * size }, (_, i) => {
    const x = i % size;
    const y = Math.floor(i / size);
    return 17 + 0.65 * guide[(size - 1 - x) * size + y];
  });
  assert.equal(suggestRotation(turned, guide, size), 1);
  assert.equal(suggestRotation(Array(size * size).fill(54), guide, size), null);
  const symmetric = Array.from({ length: size * size }, (_, i) => {
    const x = i % size - 7.5;
    const y = Math.floor(i / size) - 7.5;
    return x * x + y * y;
  });
  assert.equal(suggestRotation(symmetric, symmetric, size), null);
});

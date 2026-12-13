import test from "node:test";
import assert from "node:assert/strict";
import { inspectViews, skylineRelief, usableProfile } from "../src/photo-relief.ts";

const view = i => ({ name: i + ".png", biome: 0, file: { i } });
const reading = n => ({ relief: n / 24, profile: Array.from({length: 24}, (_, i) => i < n ? 0 : null) });

test("filters failed and sparse inputs without renumbering preview labels", async () => {
  const report = await inspectViews([1,2,3,4,5].map(view), async file => {
    if (file.i === 1) throw Error("decode");
    if (file.i === 2) return undefined;
    return reading(file.i === 3 ? 15 : 16);
  });
  assert.match(report.views[0].status, /Could not read/);
  assert.match(report.views[1].status, /40%/);
  assert.match(report.views[2].status, /Relief only/);
  assert.equal(report.readings.length, 3);
  assert.deepEqual(report.labels, ["View 4 · 4.png", "View 5 · 5.png"]);
  assert.equal(usableProfile(Array(16).fill(0)), false);
});

test("includes unlabelled screenshots in the eight image slots and ignores name-only entries", async () => {
  const files = Array.from({length: 9}, (_, i) => view(i));
  const report = await inspectViews([{name:"unlabelled.png",file:{}}, {name:"saved",biome:1}, ...files], async () => reading(24));
  assert.equal(report.labels.length, 8);
  assert.equal(report.labels[0], "View 1 · unlabelled.png");
  assert.equal(report.labels[1], "View 3 · 0.png");
  assert.equal(report.readings.length, 8);
  assert.match(report.views[9].status, /limit/);
  assert.match(report.views[10].status, /limit/);
  assert.match(report.views[1].status, /Filename only/);
});

test("flat horizon gives zero angles, blank sky has no reading", () => {
  const data = new Uint8ClampedArray(160 * 84 * 4);
  data.fill(255, 0, data.length/2);
  assert.deepEqual(skylineRelief(data,160,84).profile, Array(24).fill(0));
  data.fill(255);
  assert.equal(skylineRelief(data,160,84), undefined);
});

import { maskedColumns } from "../src/photo-relief.ts";
import { detectPatch } from "../src/patch-detector.ts";

test("HUD strokes above terrain are bridged, excluded columns stay missing", () => {
  const w = 240, h = 100;
  const pixels = new Uint8ClampedArray(w*h*4);
  pixels.fill(255,0,50*w*4);
  pixels.fill(0,10*w*4,12*w*4);
  const a = skylineRelief(pixels,w,h,70,new Set([5,12]));
  assert.equal(a.profile[5],null);
  assert.equal(a.profile[12],null);
  assert.equal(a.profile[1],0);
  assert.equal(a.profile.filter(x=>x !== null).length,22);
});

test("segmentation masks exclude skyline intersections only", () => {
  const pixels = new Uint8ClampedArray(240*100*4);
  pixels.fill(255,(240*50+20)*4,(240*50+30)*4);
  pixels.fill(255,240*90*4);
  assert.deepEqual([...maskedColumns(pixels,240,100,Array(24).fill(0),95)],[2]);
});

test("patch proposal requires bounded sides and a consistent strip of material", () => {
  const w=320, h=180;
  const pixels=new Uint8ClampedArray(w*h*4);
  assert.equal(detectPatch({data:pixels,width:w,height:h}),undefined);
  for (let y=50;y<150;y++) for(let x=120-y/2;x<200+y/2;x++)
    pixels.set([80,130,45,255],4*(y*w+Math.floor(x)));
  const patch=detectPatch({data:pixels,width:w,height:h});
  assert.equal(patch.material,"grass");
  assert.equal(patch.points.length,4);
  assert.ok(Math.abs(patch.points[0].y-50)<6);
});

test("user FOV changes projection without changing measured relief", () => {
  const pixels = new Uint8ClampedArray(240*100*4);
  pixels.fill(255,0,25*240*4);
  const a=skylineRelief(pixels,240,100,70), b=skylineRelief(pixels,240,100,95);
  assert.equal(a.relief,b.relief);
  assert.ok(b.profile[0]>a.profile[0]);
});

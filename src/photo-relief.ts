import { waterMask } from "./water-mask.ts";
import { scene } from "./scene.ts";
import { detectPatch } from "./patch-detector.ts";

export function skylineRelief(data: Uint8ClampedArray, width: number, height: number, verticalFov = 95, excluded = new Set<number>(), buildMask?:Uint8Array) {
  function sky(x: number, y: number) {
    const index = (y * width + x) * 4;
    const r = data[index], g = data[index + 1], b = data[index + 2];
    return b > 140 && b >= r - 5 && b >= g - 5 && (b - r > 20 || r > 185);
  }
  const {edges}=scene(data,width,height,excluded,verticalFov,buildMask);
  const dark = edges.filter(y=>y<height).length>width*.4 && Array.from({length:width},(_,x)=>sky(x,0)).filter(Boolean).length<width*.55;
  const segments: number[][] = Array.from({ length: 24 }, () => []);
  const lines: number[] = [];
  const focal = height / (2 * Math.tan(verticalFov * Math.PI / 360));
  for (let x = 0; x < width; x++) {
    if (excluded.has(Math.floor(x * segments.length / width))) continue;
    // Ignore narrow text, crosshairs and other short obstructions over sky.
    let y = 0;
    const gap = Math.max(1, Math.round(height * 0.025));
    let seenSky = false;
    while (y < height) {
      if(buildMask?.[Math.floor(y*128/height)*128+Math.floor(x*128/width)]){y++;continue;}
      const pixel=(y*width+x)*4;
      if(data[pixel]>200&&data[pixel+1]>120&&data[pixel+2]<90&&data[pixel]-data[pixel+1]>35){y++;continue;}
      if (sky(x,y)) { seenSky = true; y++; continue; }
      let next = y + 1;
      while (next < height && next <= y+gap && !sky(x,next)) next++;
      if (next >= height || next > y+gap) break;
      y = next;
    }
    if (dark) y=edges[x];
    else if (!seenSky) continue;
    if (y === height) continue;
    lines.push(y / height);
    // Keep angles rather than screen positions so the renderer can compensate for pitch.
    segments[Math.floor(x * segments.length / width)].push(Math.atan((height / 2 - y) / focal));
  }
  if (lines.length < width * 0.4) return undefined;
  const median = (values: number[]) => {
    values.sort((a, b) => a - b);
    const middle = Math.floor(values.length / 2);
    return values.length % 2 ? values[middle] : (values[middle - 1] + values[middle]) / 2;
  };
  lines.sort((a, b) => a - b);
  return {
    relief: lines[Math.floor(lines.length * 0.9)] - lines[Math.floor(lines.length * 0.1)],
    profile: segments.map(values => values.length ? median(values) : null),
  };
}

export async function photoRelief(file: File, verticalFov = 95, excluded = new Set<number>(), ai = false) {
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    if (image.height > image.width * 10 || image.width > image.height * 10) return undefined;
    canvas.width = 160;
    canvas.height = Math.max(1, Math.round(image.height * 160 / image.width));
    const context = canvas.getContext("2d")!;
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const contextPixels=context.getImageData(0,0,canvas.width,canvas.height).data;
    let reading = skylineRelief(contextPixels, canvas.width, canvas.height, verticalFov, excluded);
    let neural: Awaited<ReturnType<typeof import("./neural").analyze>> | undefined;
    if (ai) {
      try {
        neural=await (await import("./neural")).analyze(image,verticalFov,excluded);
      } catch (e) { console.warn("Local AI unavailable",e); }
    }
    const buildMask=neural?.buildMask;
    if(buildMask) reading=skylineRelief(contextPixels,canvas.width,canvas.height,verticalFov,excluded,buildMask)??reading;
    if(neural && neural.valid>=16){
      const predicted=neural.boundary;
      if(!reading){
        const ys=predicted.flatMap(a=>a===null?[]:[Math.tan(a)]).sort((a,b)=>a-b);
        reading={profile:predicted,relief:(ys[Math.floor(ys.length*.9)]-ys[Math.floor(ys.length*.1)])/(2*Math.tan(verticalFov*Math.PI/360))};
      }else{
        reading.profile=reading.profile.map((a,i)=>{
          const b=predicted[i];
          if(b===null || excluded.has(i))return a;
          if(a===null)return b;
          // Keep fine pixel alignment and limit the influence of a conflicting class.
          return a+Math.max(-.035,Math.min(.035,(b-a)*.35));
        });
      }
    }
    const {features,surfaces,sceneFeatures}=scene(contextPixels,canvas.width,canvas.height,excluded,verticalFov,buildMask);
    if(neural)sceneFeatures.neuralValid=neural.valid;
    if (!reading) return undefined;
    const mask=waterMask(contextPixels,canvas.width,canvas.height,reading.profile,verticalFov,buildMask);
    sceneFeatures.waterObservability=mask.filter(value=>value>=0).length/mask.length;
    if(neural && neural.valid>=16){
      for(const [index,fraction] of [[2,neural.trees],[4,neural.rock],[5,neural.wet]])
        features[index]=Math.max(features[index],Math.min(.75,fraction*3));
      sceneFeatures.foliageForest=Math.max(sceneFeatures.foliageForest,Math.min(1,neural.trees*3));
      sceneFeatures.surfaceStone=Math.max(sceneFeatures.surfaceStone,Math.min(1,neural.rock*3));
      sceneFeatures.surfaceWater=Math.max(sceneFeatures.surfaceWater,Math.min(1,neural.wet*3));
      sceneFeatures.waterConfidence=Math.max(sceneFeatures.waterConfidence,Math.min(1,neural.wet*3));
      sceneFeatures.waterVisible=sceneFeatures.waterConfidence;
      sceneFeatures.shorelineConfidence=Math.max(sceneFeatures.shorelineConfidence,Math.min(1,neural.wet*3));
      sceneFeatures.surfaceConfidence=Math.max(sceneFeatures.surfaceConfidence,neural.valid/24);
    }
    const focal = canvas.height / (2 * Math.tan(verticalFov * Math.PI / 360));
    const step = canvas.width / reading.profile.length;
    context.fillStyle = "#ff3388";
    reading.profile.forEach((angle, i) => {
      if (angle === null) return;
      const y = canvas.height / 2 - focal * Math.tan(angle);
      context.fillRect(i * step, y - 1, step, 2);
    });
    canvas.setAttribute("aria-label", "Detected skyline in pink");
    return { ...reading, waterMask:mask, features, surfaces, sceneFeatures, neural, canvas, aspect: image.width / image.height };
  } finally {
    image.close();
  }
}

type Attachment = { name: string; file?: File; excluded?: Set<number> };

export function usableProfile(profile: (number | null)[]) {
  return profile.length === 24 && profile.filter(value => value !== null).length >= 16;
}

export async function inspectViews(attachments: Attachment[], read = photoRelief, verticalFov = 95, ai=false, progress?: (n:number)=>boolean) {
  let count = 0;
  const inspect = async ({ name, file, excluded }:Attachment, index:number) => {
    const label = `View ${index + 1} · ${name}`;
    if (!file) return { label, status: "Filename only. Reattach to analyze." };
    if (++count > 8) return { label, status: "No skyline. Eight-image limit reached." };
    try {
      const reading = await read(file, verticalFov, excluded,ai);
      if (!reading) return { label, status: "No skyline. Sky boundary detected in under 40% of columns." };
      const segments = reading.profile.filter(value => value !== null).length;
      const status = usableProfile(reading.profile) ? "Skyline and relief" : "Relief only. Skyline needs 16 segments";
      return { label, status: `${status} (${segments}/24)`, reading };
    } catch {
      return { label, status: "No skyline. Could not read the image." };
    }
  };
  const views=[];
  for(const [i,attachment] of attachments.entries()){
    if(progress && !progress(i+1))break;
    views.push(await inspect(attachment,i));
  }
  const readings = views.flatMap(view => view.reading ? [view.reading] : []);
  const labels = views.filter(view => view.reading && usableProfile(view.reading.profile)).map(view => view.label);
  return { views, readings, labels, verticalFov, ai };
}

export function showDiagnostics(container: HTMLElement, report?: Awaited<ReturnType<typeof inspectViews>>) {
  container.replaceChildren();
  container.hidden = !report;
  if (!report) return;
  const summary = document.createElement("summary");
  summary.textContent = `Screenshot checks · ${report.labels.length} of ${report.views.length} views usable for skyline matching`;
  const note = document.createElement("p");
  note.textContent = `Check the pink line against the terrain. Snow can look like sky. Matching assumes a ${report.verticalFov}° vertical field of view.`;
  container.append(summary, note);
  for (const { label, status, reading } of report.views) {
    const row = document.createElement("p");
    row.textContent = `${label} — ${status}`;
    if (reading) {
      row.append(reading.canvas);
      if (report.ai) {
        const n=reading.neural;
        row.append(n ? `Local AI · ${n.valid}/24 skyline segments · ${n.valid>=16?"blended":"pixel fallback"}. Blue sky, cyan water, green trees, red exclusions. Brighter means closer.` : "Local AI unavailable. Used pixel analysis.");
        if(n){ n.map.style.aspectRatio=String(reading.aspect); row.append(n.map); }
      }
    }
    container.append(row);
  }
  container.toggleAttribute("open", report.labels.length < report.views.length);
}

// A user-supplied segmentation mask can be exported by any model.
// Only exclusions intersecting an observed skyline can affect the search.
export function maskedColumns(data: Uint8ClampedArray, width: number, height: number,
  profile: (number | null)[], fov: number) {
  const columns = new Set<number>();
  const focal = height / (2 * Math.tan(fov*Math.PI/360));
  profile.forEach((angle, i) => {
    if (angle === null) return;
    const y = Math.round(height/2-focal*Math.tan(angle));
    let blocked = 0;
    const left = Math.floor(i*width/profile.length), end = Math.floor((i+1)*width/profile.length);
    for (let x=left; x<end; x++) {
      for (let j=Math.max(0,y-3);j<=Math.min(height-1,y+3);j++) {
        const offset = (j*width+x)*4;
        if (data[offset+3] >= 128 && data[offset] >= 128) { blocked++; break; }
      }
    }
    if (blocked > (end-left)*0.25) columns.add(i);
  });
  return columns;
}

export async function reviewFrame(file: File, panel: HTMLElement, excluded: Set<number>,
  changed: () => void, useCamera: () => void) {
  const hint = document.createElement("small");
  panel.append(hint);
  try {
    const image = await createImageBitmap(file);
    const canvas = document.createElement("canvas");
    canvas.width = Math.min(960, image.width);
    canvas.height = Math.min(1600, Math.round(canvas.width * image.height / image.width));
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    image.close();
    const data = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const patch = detectPatch(data);
    const profile = (await photoRelief(file))?.profile;
    const step = canvas.width / 24;
    function draw() {
      ctx.putImageData(data, 0, 0);
      if (patch) {
        ctx.beginPath();
        patch.points.forEach(({x,y},i) => i ? ctx.lineTo(x,y) : ctx.moveTo(x,y));
        ctx.closePath();
        ctx.strokeStyle = "#00ffbc";
        ctx.lineWidth = 3;
        ctx.stroke();
      }
      for (let i=0; i<24; i++) {
        const angle = profile?.[i];
        if (excluded.has(i)) {
          ctx.fillStyle = "rgba(255,60,55,0.5)";
          ctx.fillRect(i*step,0,step,canvas.height);
        } else if (angle != null) {
          ctx.fillStyle = "#ff3388";
          const y = canvas.height * (1 - Math.tan(angle) / Math.tan(95*Math.PI/360))/2;
          ctx.fillRect(i*step,y-2,step,4);
        }
      }
      hint.textContent = (profile ? "Pink marks the skyline. Click a column to ignore a HUD, build or held item. Click again to restore. " : "No usable skyline. ") +
        (patch ? `Green outlines possible ${patch.material}. Check it before use. ` : "No clear flat patch. ") +
        `${excluded.size} columns excluded.`;
    }
    canvas.addEventListener("click", event => {
      const box = canvas.getBoundingClientRect();
      const i = Math.max(0, Math.min(23, Math.floor(24*(event.clientX-box.left)/box.width)));
      if (!excluded.delete(i)) excluded.add(i);
      draw();
      changed();
    });
    const restore = document.createElement("button");
    restore.type = "button";
    restore.textContent = "Restore all columns";
    restore.onclick = () => { excluded.clear(); draw(); changed(); };
    const camera = document.createElement("button");
    camera.type = "button";
    camera.textContent = "Check blocks in camera finder";
    camera.onclick = useCamera;
    panel.append(canvas, restore, camera);
    if (profile) {
      const label = document.createElement("label");
      label.textContent = "Optional segmentation mask · PNG, white to ignore, black to keep";
      const input = document.createElement("input");
      input.type = "file";
      input.accept = "image/png";
      input.onchange = async () => {
        const mask = input.files?.[0];
        input.value = "";
        if (!mask) return;
        try {
          const bitmap = await createImageBitmap(mask);
          const surface = document.createElement("canvas");
          surface.width = canvas.width;
          surface.height = canvas.height;
          const pen = surface.getContext("2d")!;
          try {
            if (Math.abs(bitmap.width/bitmap.height-canvas.width/canvas.height)>0.02) {
              hint.textContent = "Mask and frame must have the same aspect ratio.";
              return;
            }
            pen.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
          } finally { bitmap.close(); }
          const maskData = pen.getImageData(0,0,canvas.width,canvas.height);
          const added = maskedColumns(maskData.data,canvas.width,canvas.height,profile,95);
          for (const i of added) excluded.add(i);
          draw();
          changed();
        } catch { hint.textContent = "Cannot read this mask. Choose a PNG."; }
      };
      label.append(input);
      panel.append(label);
    }
    draw();
  } catch {
    hint.textContent = "Unable to preview this frame.";
  }
}

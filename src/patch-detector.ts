import { snapPatchCorners } from "./camera-corners.ts";
type Raster = Pick<ImageData, "data" | "width" | "height">;
type Strip = { left: number; right: number; y: number; material: string };

// Coarse colour + texture proposal only. The rotation reader checks the actual
// installed texture. Never submit coordinates based on this classification.
export function detectPatch(image: Raster) {
  const {width, height, data} = image;
  if (width < 96 || height < 64) return;
  const step = Math.max(2, Math.floor(width / 200));
  const cols = Math.floor(width / step), rows = Math.floor(height / step);
  const strips: Strip[][] = [];
  for (let y = 0; y < rows; y++) {
    const row: string[] = [];
    for (let x = 0; x < cols; x++) {
      let r = 0, g = 0, b = 0, sum = 0;
      for (let k = 0; k < step; k++) for (let j = 0; j < step; j++) {
        const i = ((y*step+k)*width+x*step+j)*4;
        r += data[i]; g += data[i+1]; b += data[i+2]; sum += data[i+1] ** 2;
      }
      const n = step*step;
      r /= n; g /= n; b /= n;
      const gray = Math.max(r,g,b) - Math.min(r,g,b) < 14;
      row.push(g > r*1.1 && g > b*1.27 && g > 55 ? "grass"
        : r > 165 && g > 145 && r > b*1.15 && g > r*0.83 ? "sand"
        : r > g*1.21 && b < g*0.9 && r > 85 && r < 176 ? "dirt"
        : gray && g >= 30 && g < 121 ? (sum/n-g*g > 360 ? "bedrock" : "deepslate") : "");
    }
    const runs: Strip[] = [];
    for (let i=1; i<cols-1; i++) {
      const material = row[i];
      if (!material) continue;
      let end=i;
      for (let j=i+1; j<cols && j<=end+3; j++) {
        if (row[j]===material || (["bedrock","deepslate"].includes(material) && ["bedrock","deepslate"].includes(row[j]))) end=j;
      }
      if (end-i>=cols*0.11 && i>2 && end<cols-3) {
        const gray = material==="bedrock" || material==="deepslate";
        const noisy = gray && row.slice(i,end+1).filter(cell=>cell==="bedrock").length>(end-i)*0.22;
        runs.push({left:i, right:end+1, y, material:gray ? noisy ? "bedrock":"deepslate" : material});
      }
      i=end;
    }
    strips.push(runs);
  }
  let best: {top: Strip; bottom: Strip; score:number} | undefined;
  for (const top of strips.flat()) {
    for (let y=top.y+Math.max(6,Math.floor(rows*0.12));y<rows-1;y++) for (const bottom of strips[y]) {
      if (top.material !== bottom.material || bottom.right-bottom.left < (top.right-top.left)*0.88) continue;
      const dy = y-top.y;
      if (Math.max(Math.abs(top.left-bottom.left),Math.abs(top.right-bottom.right)) > dy*1.6) continue;
      let good = 0;
      for (let k=1;k<=12;k++) {
        const t=k/13;
        const l=top.left+(bottom.left-top.left)*t, r=top.right+(bottom.right-top.right)*t;
        if (strips[top.y+Math.round(dy*t)].some(s=>s.material===top.material && Math.abs(s.left-l)+Math.abs(s.right-r)<cols*0.045)) good++;
      }
      if (good<10) continue;
      const score = dy * (top.right-top.left+bottom.right-bottom.left) * good;
      if (!best || score>best.score) best={top,bottom,score};
    }
  }
  if (!best) return;
  const {top,bottom} = best;
  const points = [[top.left,top.y],[top.right,top.y],[bottom.right,bottom.y+1],[bottom.left,bottom.y+1]]
    .map(([x,y])=>({x:x*step,y:y*step}));
  return { material:top.material, points:snapPatchCorners(image,points,Math.max(6,width/70)) };
}

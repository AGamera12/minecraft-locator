// Fixed screen-space guards and a texture boundary detector for dusk/night frames.
export function scene(data:Uint8ClampedArray,w:number,h:number,excluded:Set<number>) {
  const edges:number[]=[];
  const wet=[0,0,0], visible=[0,0,0];
  let sand=0, mud=0, gravel=0, glass=0, plank=0, wool=0, concrete=0, cobble=0, torch=0;
  let olive=0,pine=0,snow=0,stone=0,water=0,leaf=0,total=0;
  let heights:number[]=[];
  let skyPixels=0,groundPixels=0;
  for(let x=0;x<w;x++){
    let edge=h, run=0;
    for(let y=2;y<h*.85;y++){
      const u=x/w,v=y/h,i=(y*w+x)*4;
      if(excluded.has(Math.floor(u*24)) || (v>.61&&(u<.36||u>.72)) ||
        (Math.abs(u-.5)<.018&&Math.abs(v-.5)<.03) || (v<.13&&(u<.28||u>.75)))continue;
      const r=data[i],g=data[i+1],b=data[i+2];
      const luminance=(r+g+b)/3;
      const isSky=b>140&&b>=r-5&&b>=g-5&&(b-r>20||r>185);
      if(isSky)skyPixels++;else groundPixels++;
      heights.push(y/h);
      const green=g>r*1.08&&g>b*1.17;
      const brown=r>g*1.18&&g>b*1.13&&r>b*1.48;
      const moss=r>b*1.45&&g>b*1.55&&Math.abs(r-g)<g*.16;
      const texture=Math.abs(g-data[i-4*w+1])+Math.abs(g-data[i-8*w+1]);
      const gray=Math.max(r,g,b)-Math.min(r,g,b)<15;
      const ground=green||moss||(brown&&texture>9)||(gray&&texture>20&&g>42);
      run=ground?run+1:0;
      if(run>=3&&edge===h)edge=y-2;
      if(y<edge||v<.2)continue;
      total++;
      if(r>g*1.08&&r>b*1.3&&g>55&&g<150)mud++;
      if(gray&&texture>18&&luminance>100)gravel++;
      if((b>r*1.15&&b>g*1.08&&luminance>155)||(r>175&&g>175&&b>175))glass++;
      if(r>g*1.08&&g>b*1.05&&r>75&&r<170)plank++;
      if(Math.max(r,g,b)-Math.min(r,g,b)<18&&luminance>110)wool++;
      if(Math.max(r,g,b)>150&&Math.abs(r-g)>15&&Math.abs(g-b)>10)concrete++;
      if(gray&&texture>18&&luminance<120)cobble++;
      if(r>200&&g>120&&b<90)torch++;
      if(moss&&g<104)olive++;
      if(green&&b>r*.86&&g<108)pine++;
      if(green)leaf++;
      if(gray&&g>156)snow++;
      if(gray&&g>48&&g<150)stone++;
      const sector=Math.floor(u*3);
      visible[sector]++;
      if(b>r*1.32&&b>g*1.11&&b>65){water++;wet[sector]++;}
      if(r>115 && g>105 && b>65 && r>=g && r<g*1.18 && g>b*1.18 && g<b*1.65 && texture>3) sand++;
    }
    edges.push(edge);
  }
  const cue=(n:number,scale:number)=>Math.min(1,n/Math.max(1,total)/scale);
  const sorted=edges.filter(y=>y<h).sort((a,b)=>a-b);
  const median=(sorted.length?sorted[Math.floor(sorted.length/2)/1]:h)/h;
  const skyFraction=Math.min(1,skyPixels/Math.max(1,skyPixels+groundPixels));
  const terrainFraction=1-skyFraction;
  const low=sorted[Math.floor(sorted.length*.1)]??h;
  const high=sorted[Math.floor(edges.length*.9)]??h;
  const elevationContrast=Math.min(1,Math.max(0,(high-low)/Math.max(1,h)));
  const cliff=edges.reduce((n,e,i,a)=>n+(i?Math.abs(e-a[i-1])/h>0.12?1:0:0),0)/Math.max(1,edges.length);
  const undulating=1-Math.abs(elevationContrast-.35)/.35;
  const steep=Math.min(1,cliff*2);
  const valley=edges.reduce((n,e)=>n+(e<h*.72?1:0),0)/Math.max(1,edges.length);
  const buildEvidence=(glass+plank+wool+concrete+cobble+torch)/Math.max(1,total);
  const buildMaskConfidence=Math.min(1,buildEvidence*8);
  const visibleNatural=Math.max(1,total-buildEvidence);
  const waterConfidence=Math.min(1,water/visibleNatural/.065);
  const shorelineConfidence=water>0&&wet.some((n,i)=>n>0&&visible[i]>0)?1:0;
  // Positive-only hints. Missing sectors can be occluded by video overlays.
  const surfaces=[...wet.map((n,i)=>Math.min(1,n/Math.max(1,visible[i])/.14)),cue(sand,.08)];
  return {edges,surfaces,
    features:[cue(olive,.12),cue(pine,.1),cue(leaf,.24),cue(snow,.005),cue(stone,.06),cue(water,.065)],
    sceneFeatures:{
      horizonY:median,
      skyFraction,
      terrainFraction,
      thetaImg:Math.atan((.5-median)*2),
      cameraHeight:elevationContrast>.55?1:.5,
      reliefFlat:Math.max(0,1-elevationContrast-cliff),
      reliefUndulating:Math.max(0,undulating),
      reliefSteep:steep,
      elevationContrast,
      cliffRidge:Math.min(1,cliff),
      valleyBasin:Math.min(1,valley),
      waterVisible:waterConfidence,
      waterConfidence,
      shorelineConfidence,
      buildMaskConfidence,
      foliageSwamp:cue(olive,.12),
      foliageForest:cue(leaf,.24),
      foliageTaiga:cue(pine,.1),
      surfaceGrass:cue(leaf,.24),
      surfaceMud:cue(mud,.08),
      surfaceSand:cue(sand,.08),
      surfaceGravel:cue(gravel,.08),
      surfaceStone:cue(stone,.06),
      surfaceSnow:cue(snow,.005),
      surfaceWater:cue(water,.065)
    }};
}

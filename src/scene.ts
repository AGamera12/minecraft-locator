// Fixed screen-space guards and a texture boundary detector for dusk/night frames.
export function scene(data:Uint8ClampedArray,w:number,h:number,excluded:Set<number>) {
  const edges:number[]=[];
  const wet=[0,0,0], visible=[0,0,0];
  let sand=0;
  let olive=0,pine=0,snow=0,stone=0,water=0,leaf=0,total=0;
  for(let x=0;x<w;x++){
    let edge=h, run=0;
    for(let y=2;y<h*.85;y++){
      const u=x/w,v=y/h,i=(y*w+x)*4;
      if(excluded.has(Math.floor(u*24)) || (v>.61&&(u<.36||u>.72)) ||
        (Math.abs(u-.5)<.018&&Math.abs(v-.5)<.03) || (v<.13&&(u<.28||u>.75)))continue;
      const r=data[i],g=data[i+1],b=data[i+2];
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
  // Positive-only hints. Missing sectors can be occluded by video overlays.
  const surfaces=[...wet.map((n,i)=>Math.min(1,n/Math.max(1,visible[i])/.14)),cue(sand,.08)];
  return {edges,surfaces,features:[cue(olive,.12),cue(pine,.1),cue(leaf,.24),cue(snow,.005),cue(stone,.06),cue(water,.065)]};
}

// Row-major 24 × 16 screen mask. -1 means sky, obstruction or insufficient
// colour evidence. Do not treat unclassified pixels as land.
export function waterMask(data:Uint8ClampedArray,w:number,h:number,profile:(number|null)[],fov:number,buildMask?:Uint8Array) {
  const wet=new Uint16Array(384), dry=new Uint16Array(384);
  const focal=h/(2*Math.tan(fov*Math.PI/360));
  for(let y=1;y<h*.86;y++) for(let x=0;x<w;x++){
    const u=(x+.5)/w,v=(y+.5)/h,col=Math.floor(u*24),e=profile[col];
    if(e==null || y<h/2-focal*Math.tan(e)+2 || (v>.61&&(u<.36||u>.72)) ||
        (v>.78&&u>.2&&u<.8) || (v>.68&&u<.42) ||
        (Math.abs(u-.5)<.018&&Math.abs(v-.5)<.03) ||
        (v<.13&&(u<.28||u>.75)))continue;
    if(buildMask?.[Math.floor(y*128/h)*128+Math.floor(x*128/w)])continue;
    const k=4*(y*w+x), r=data[k],g=data[k+1],b=data[k+2];
    if(r>200&&g>120&&b<90&&r-g>35)continue;
    const bin=Math.floor(v*16)*24+col;
    if(b>r*1.32 && b>g*1.1 && b-r>Math.max(18,b*.12) && b>40)wet[bin]++;
    else if((r>b*1.3&&r>g*1.06)||(Math.max(r,g,b)-Math.min(r,g,b)<Math.max(12,g*.08)&&g>48)) dry[bin]++;
  }
  return Array.from(wet,(n,i)=>n+dry[i]<5?-1:n>dry[i]*1.3?1:dry[i]>n*2?0:-1);
}

import * as ort from "onnxruntime-web/wasm";

ort.env.wasm.numThreads = 1;
ort.env.wasm.wasmPaths = { mjs:new URL("/ort-wasm-simd-threaded.mjs",location.href).href, wasm: new URL("/ort-wasm-simd-threaded.wasm", location.href).href };

const sessions = new Map<string,Promise<ort.InferenceSession>>();
async function infer(name:string, image:ImageBitmap, width:number,height:number) {
  let model=sessions.get(name);
  if (!model) {
    model=ort.InferenceSession.create('/'+name+'-model_quantized.onnx',{executionProviders:['wasm']});
    sessions.set(name,model);
    model.catch(()=>sessions.delete(name));
  }
  const session=await model;
  const canvas=document.createElement("canvas");
  canvas.width=width; canvas.height=height;
  const ctx=canvas.getContext("2d")!;
  ctx.drawImage(image,0,0,width,height);
  const rgba=ctx.getImageData(0,0,width,height).data;
  const area=width*height;
  // Lift dark terrain without changing the original pixels used for biome colours.
  let luminance=0;
  for(let i=0;i<area;i++)luminance+=rgba[4*i+1];
  const gamma=luminance/area<80 ? .6:1;
  const lut=Float32Array.from({length:256},(_,i)=>(i/255)**gamma);
  const input=new Float32Array(area*3);
  const means=[.485,.456,.406],std=[.229,.224,.225];
  for(let c=0;c<3;c++) for(let i=0;i<area;i++)
    input[c*area+i]=(lut[rgba[4*i+c]]-means[c])/std[c];
  const result=await session.run({pixel_values:new ort.Tensor("float32",input,[1,3,height,width])});
  return result[session.outputNames[0]].data as Float32Array;
}

const water=new Set([21,26,60,128]);
const obstruction=new Set([1,12,25,84,130,141]);
const terrain=new Set([4,9,13,16,17,34,...water]);
export async function analyze(image:ImageBitmap,fov:number,excluded:Set<number>) {
  const logits=await infer("sky",image,512,512);
  const dw=392, dh=14*Math.round(Math.max(10,Math.min(32,28*image.height/image.width)));
  const depth=await infer("depth",image,dw,dh);
  const sorted=depth.slice().sort();
  const low=sorted[Math.floor(sorted.length*.02)];
  const range=Math.max(.001,sorted[Math.floor(sorted.length*.98)]-low);
  const size=128,area=size*size;
  const labels=new Uint8Array(area);
  const buildMask=new Uint8Array(area);
  const near=new Float32Array(area);
  const map=document.createElement("canvas");
  map.width=size; map.height=size;
  const ctx=map.getContext("2d")!;
  const pixels=ctx.createImageData(size,size);
  let wet=0,trees=0,rock=0,visible=0;
  for(let i=0;i<area;i++){
    const x=i%size,y=Math.floor(i/size);
    let id=0;
    for(let c=1;c<150;c++) if(logits[i+c*area]>logits[i+id*area])id=c;
    const d=near[i]=Math.max(0,Math.min(1,(depth[Math.floor(y*dh/size)*dw+Math.floor(x*dw/size)]-low)/range));
    const semanticBuild=obstruction.has(id);
    buildMask[i]=semanticBuild?1:0;
    const mask=excluded.has(Math.floor(x*24/size))||y>111||(y>78&&(x<38||x>93))||semanticBuild;
    labels[i]=mask?255:id;
    if(!mask&&id!==2){
      visible++;
      if(water.has(id))wet++;
      if(id===4)trees++;
      if(id===34)rock++;
    }
    const color=mask?[138,52,77]:id===2?[76,149,232]:water.has(id)?[25,210,226]:id===4?[58,188,102]:[190,166,119];
    for(let c=0;c<3;c++) pixels.data[i*4+c]=color[c]*(.52+.48*d);
    pixels.data[i*4+3]=255;
  }
  ctx.putImageData(pixels,0,0);
  const columns:number[][]=Array.from({length:24},()=>[]);
  for(let x=0;x<size;x++){
    let sky=0;
    for(let y=0;y<108;y++){
      const i=y*size+x;
      if(labels[i]===255)break;
      if(labels[i]===2){sky++;continue;}
      if(!terrain.has(labels[i])||sky<5||near[i]>.7||labels[i+size]===2)break;
      columns[Math.floor(x*24/size)].push(y/size);
      break;
    }
  }
  const boundary=columns.map(a=>a.length<3?null:Math.atan((1-2*a.sort((x,y)=>x-y)[Math.floor(a.length/2)])*Math.tan(fov*Math.PI/360)));
  const valid=boundary.filter(x=>x!==null).length;
  return {boundary,map,valid,wet:wet/Math.max(1,visible),trees:trees/Math.max(1,visible),rock:rock/Math.max(1,visible),buildMask};
}

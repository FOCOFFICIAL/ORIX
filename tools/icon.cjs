// npm install --prefix work @resvg/resvg-js
const fs=require("fs"),{Resvg}=require("../work/node_modules/@resvg/resvg-js");
const svg=fs.readFileSync("assets/orix.svg");
const sizes=[16,20,24,32,40,48,64,128,256];
const hdr=Buffer.alloc(6+16*sizes.length);
hdr.writeUInt16LE(1,2);
hdr.writeUInt16LE(sizes.length,4);
let offset=hdr.length;
const images=sizes.map((width,i)=>{
 const png=new Resvg(svg,{fitTo:{mode:"width",value:width}}).render().asPng();
 const j=6+i*16;
 hdr[j]=hdr[j+1]=width%256;
 hdr.writeUInt16LE(1,j+4); hdr.writeUInt16LE(32,j+6);
 hdr.writeUInt32LE(png.length,j+8); hdr.writeUInt32LE(offset,j+12); offset+=png.length;
 if(width===128)fs.writeFileSync("assets/orix.png",png);
 return png;
});
fs.writeFileSync("assets/orix.ico",Buffer.concat([hdr,...images]));

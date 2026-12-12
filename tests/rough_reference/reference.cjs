// Excalidraw 4372494's sloppy package preserves Rough.js 4.6.4 operations.
const rough = require("roughjs/bundled/rough.cjs.js");
const generator = rough.generator();
const result = [];
for (const seed of [7,1729,41234]) {
for (const kind of ["line", "rectangle", "ellipse", "curve", "polygon", "path"]) {
  for (const roughness of [0, 1, 2]) {
    for (const fill of ["none", "solid", "hachure", "cross-hatch"]) {
      const options = {seed,roughness,bowing:1,strokeWidth:2,fillWeight:1,hachureGap:8,
        preserveVertices:(kind==="curve" || kind==="path") || roughness<2};
      if (kind==="ellipse") options.curveFitting=1;
      if (fill!=="none") Object.assign(options,{fill:"#80bfff",fillStyle:fill});
      const points=[[10,20],[90,120],[170,35],[240,90]];
      const args=kind==="path"?["M 32 0 L 198 0 Q 230 0, 230 32 L 230 108 Q 230 140, 198 140 L 32 140 Q 0 140, 0 108 L 0 32 Q 0 0, 32 0"]:kind==="line"?[10,20,240,90]:kind==="rectangle"?[10,20,230,140]:kind==="ellipse"?[125,90,230,140]:[points];
      const drawing=generator[kind](...args,options);
      result.push({case:`${seed}-${kind}-${roughness}-${fill}`,sets:drawing.sets.map(({type,ops})=>({type,ops}))});
    }
  }
}
}
console.log(JSON.stringify(result));

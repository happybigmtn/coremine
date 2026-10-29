// node scene.mjs OUT.json -- read-only dump of the reference's live Babylon scene: engine, camera rig and
// named camera targets, lights, shadow generators, image processing, effect layers, post processes,
// materials (class and PBR/standard parameters), and the mesh list (name, enabled, material, parent).
// Only properties are read; no scene method that changes state is called. No geometry or texture is copied.
import fs from 'node:fs/promises';
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
const r = await G.ev(`(()=>{
const cv=document.querySelector('canvas');const fk=Object.keys(cv).find(k=>k.startsWith('__reactFiber'));let f=cv[fk];let game=null;for(let i=0;f&&i<6;i++,f=f.return)if(f.stateNode&&f.stateNode.game){game=f.stateNode.game;break}
const s=game.scene;const r3=x=>typeof x==='number'?Math.round(x*1e4)/1e4:x;const v3=v=>v&&typeof v.x==='number'?[r3(v.x),r3(v.y),r3(v.z)]:v&&typeof v.r==='number'?[r3(v.r),r3(v.g),r3(v.b)].concat(v.a!==undefined?[r3(v.a)]:[]):v;
const cam=s.activeCamera;const eng=s.getEngine();
const ip=s.imageProcessingConfiguration;
const mats=s.materials.map(m=>{const o={name:m.name,cls:m.getClassName(),alpha:r3(m.alpha),backFaceCulling:m.backFaceCulling};for(const k of ['albedoColor','diffuseColor','emissiveColor','specularColor','ambientColor','reflectivityColor'])if(m[k])o[k]=v3(m[k]);for(const k of ['metallic','roughness','microSurface','specularPower','environmentIntensity','directIntensity','emissiveIntensity','useAlphaFromAlbedoTexture','unlit','disableLighting'])if(m[k]!==undefined&&m[k]!==null)o[k]=r3(m[k]);if(m.clearCoat)o.clearCoat=m.clearCoat.isEnabled?{intensity:r3(m.clearCoat.intensity),roughness:r3(m.clearCoat.roughness)}:false;for(const k of ['albedoTexture','diffuseTexture','emissiveTexture','bumpTexture','reflectionTexture','metallicTexture','opacityTexture','lightmapTexture','ambientTexture'])if(m[k])o[k]=(m[k].name||'').split('/').pop().split('?')[0].slice(0,60);return o});
const lights=s.lights.map(l=>({name:l.name,cls:l.getClassName(),intensity:r3(l.intensity),diffuse:v3(l.diffuse),specular:v3(l.specular),groundColor:v3(l.groundColor),direction:v3(l.direction),position:v3(l.position),angle:r3(l.angle),exponent:r3(l.exponent),range:r3(l.range),enabled:l.isEnabled(),shadow:!!l.getShadowGenerator&&!!l.getShadowGenerator()}));
const shadows=s.lights.filter(l=>l.getShadowGenerator&&l.getShadowGenerator()).map(l=>{const g=l.getShadowGenerator();return {light:l.name,cls:g.getClassName(),mapSize:g.getShadowMap()&&g.getShadowMap().getSize(),usePCF:g.usePercentageCloserFiltering,filteringQuality:g.filteringQuality,bias:r3(g.bias),darkness:r3(g.darkness),casters:(g.getShadowMap()&&g.getShadowMap().renderList||[]).length}});
const meshes=s.meshes.map(m=>({name:m.name,enabled:m.isEnabled(),visible:m.isVisible,material:m.material&&m.material.name,parent:m.parent&&m.parent.name,receiveShadows:m.receiveShadows,verts:m.getTotalVertices?m.getTotalVertices():null,pos:v3(m.getAbsolutePosition())}));
const ct={};for(const [k,t] of Object.entries(game.cameraManager.cameraTargets||{})){ct[k]={target:v3(t.target),alpha:r3(t.alpha),beta:r3(t.beta),radius:r3(t.radius),animateFrom:Object.fromEntries(Object.entries(t.animateFrom||{}).map(([a,b])=>[a,{duration:b.duration,easing:b.easingFunc&&b.easingFunc.constructor&&b.easingFunc.constructor.name,easingFuncMode:b.easingFunc&&b.easingFunc._easingMode,easingMode:b.easingMode,inTangent:v3(b.inTangent),outTangent:v3(b.outTangent)}]))}}
return {engine:{version:eng.constructor.Version||null,webgl:eng.webGLVersion,hardwareScaling:eng.getHardwareScalingLevel(),render:[eng.getRenderWidth(),eng.getRenderHeight()],fps:r3(eng.getFps())},
 camera:{cls:cam.getClassName(),name:cam.name,fov:r3(cam.fov),fovMode:cam.fovMode,minZ:r3(cam.minZ),maxZ:r3(cam.maxZ),alpha:r3(cam.alpha),beta:r3(cam.beta),radius:r3(cam.radius),target:v3(cam.target),position:v3(cam.position),wrapperDefaultTweenDuration:game.camera.defaultTweenDuration,currentTarget:game.cameraManager.currentTarget},
 cameraTargets:ct,
 scene:{clearColor:v3(s.clearColor),ambientColor:v3(s.ambientColor),environmentIntensity:r3(s.environmentIntensity),environmentTexture:s.environmentTexture&&(s.environmentTexture.name||'').split('/').pop(),fog:s.fogMode,postProcessesEnabled:s.postProcessesEnabled,shadowsEnabled:s.shadowsEnabled},
 imageProcessing:ip&&{enabled:ip.isEnabled,toneMappingEnabled:ip.toneMappingEnabled,toneMappingType:ip.toneMappingType,exposure:r3(ip.exposure),contrast:r3(ip.contrast),vignetteEnabled:ip.vignetteEnabled,colorCurvesEnabled:ip.colorCurvesEnabled,colorGradingEnabled:ip.colorGradingEnabled},
 effectLayers:(s.effectLayers||[]).map(e=>({name:e.name,cls:e.getClassName(),intensity:r3(e.intensity),blurKernelSize:e.blurKernelSize||(e._options&&e._options.blurKernelSize)})),
 postProcesses:(s.postProcesses||[]).map(p=>p.name).concat((cam._postProcesses||[]).filter(Boolean).map(p=>p.name)),
 pipelines:s.postProcessRenderPipelineManager?Object.keys(s.postProcessRenderPipelineManager._renderPipelines||{}):[],
 particleSystems:s.particleSystems.map(p=>p.name),
 lights,shadows,materials:mats,meshes}})()`, 30000);
await fs.writeFile(process.argv[2], JSON.stringify(r, null, 1));
console.log('meshes', r.meshes.length, 'materials', r.materials.length, 'lights', r.lights.length, JSON.stringify(r.imageProcessing), JSON.stringify(r.engine), JSON.stringify(r.effectLayers));
c.close(); process.exit(0);

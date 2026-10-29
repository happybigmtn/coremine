// node gpu.mjs -- WebGL2 renderer string and a 3 s rAF frame-interval sample on about:blank
import { connect, evaluate } from './cdp.mjs';
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
const t = targetInfos.find(t => t.type === 'page');
const s = (await c.send('Target.attachToTarget', { targetId: t.targetId, flatten: true })).sessionId;
console.log(await evaluate(c, s, `(()=>{const cv=document.createElement('canvas');const gl=cv.getContext('webgl2');if(!gl)return 'no webgl2';const d=gl.getExtension('WEBGL_debug_renderer_info');return gl.getParameter(d?d.UNMASKED_RENDERER_WEBGL:gl.RENDERER)+' dpr='+devicePixelRatio+' '+innerWidth+'x'+innerHeight})()`));
console.log(await evaluate(c, s, `new Promise(r=>{const d=[];let p=performance.now();const f=t=>{d.push(t-p);p=t;if(d.length<180)requestAnimationFrame(f);else{d.sort((a,b)=>a-b);r(JSON.stringify({p50:d[90].toFixed(2),p95:d[171].toFixed(2),max:d[179].toFixed(2)}))}};requestAnimationFrame(f)})`, { ms: 20000 }));
c.close(); process.exit(0);

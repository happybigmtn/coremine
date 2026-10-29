// node fps.mjs -- 4 s rAF interval sample inside the game frame (read-only)
import { connect, attachGame } from './cdp.mjs';
const c = await connect(); const G = await attachGame(c);
console.log(await G.ev(`new Promise(r=>{const d=[];let p=performance.now();const f=t=>{d.push(t-p);p=t;if(t-d[0]<0||d.length<240)requestAnimationFrame(f);else{d.sort((a,b)=>a-b);r(JSON.stringify({n:d.length,p50:d[d.length>>1].toFixed(1),p90:d[Math.floor(d.length*.9)].toFixed(1),max:d[d.length-1].toFixed(1)}))}};requestAnimationFrame(f)})`, 30000));
c.close(); process.exit(0);

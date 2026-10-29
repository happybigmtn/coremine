// node calib.mjs  -- A/V sync calibration in a scratch tab: five white flashes, each with a 1 kHz 30 ms beep
// scheduled on the same output timestamp; prints epoch times so the recording's offsets can be measured.
import { connect, evaluate, sleep } from './cdp.mjs';
const c = await connect();
const { targetId } = await c.send('Target.createTarget', { url: 'about:blank' });
const s = (await c.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
await c.send('Page.bringToFront', {}, s);
// a user gesture so the AudioContext may start
await c.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 10, y: 10, button: 'left', clickCount: 1 }, s);
await c.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 10, y: 10, button: 'left', clickCount: 1 }, s);
const r = await evaluate(c, s, `(async()=>{document.body.style.margin=0;document.body.style.background='#000';document.documentElement.style.background='#000';
 const ctx=new AudioContext(); await ctx.resume(); const out=[];
 for(let i=0;i<5;i++){ await new Promise(r=>setTimeout(r,700));
   const ts=ctx.getOutputTimestamp(); const lead=0.3; const when=ctx.currentTime+lead;
   // epoch time the sample at 'when' reaches the output, per Chromium's own output timestamp
   const playEpoch=performance.timeOrigin+ts.performanceTime+(when-ts.contextTime)*1000;
   const o=ctx.createOscillator(); o.frequency.value=1000; const g=ctx.createGain(); g.gain.value=0.5; o.connect(g).connect(ctx.destination); o.start(when); o.stop(when+0.03);
   const flashAt=playEpoch-performance.timeOrigin; let flashEpoch=null;
   await new Promise(res=>{const f=t=>{if(performance.now()>=flashAt-8){document.body.style.background='#fff';document.documentElement.style.background='#fff';flashEpoch=performance.timeOrigin+performance.now();requestAnimationFrame(()=>requestAnimationFrame(()=>{setTimeout(()=>{document.body.style.background='#000';document.documentElement.style.background='#000';res()},100)}))}else requestAnimationFrame(f)};requestAnimationFrame(f)});
   out.push({beepEpoch:playEpoch,flashEpoch,baseLatency:ctx.baseLatency,outputLatency:ctx.outputLatency}); }
 return out})()`, { ms: 30000 });
console.log(JSON.stringify(r));
await c.send('Target.closeTarget', { targetId });
c.close(); process.exit(0);

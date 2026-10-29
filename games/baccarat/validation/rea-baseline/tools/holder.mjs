// node holder.mjs PROFILE -- keeps phone emulation (viewport, DPR, UA, touch) applied to the game tab for as long
// as it runs (CDP overrides end when their session detaches). Started after launch.mjs, before toplevel.mjs.
import { connect, sleep } from './cdp.mjs';
import { PROFILES_EXPORT } from './profiles.mjs';
const P = PROFILES_EXPORT[process.argv[2] || 'portrait'];
const UA = 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36';
const c = await connect();
const apply = async (s, page) => {
  if (!P.mobile) { if (page) await c.send('Emulation.setDeviceMetricsOverride', { width: P.w, height: P.h, deviceScaleFactor: P.dpr, mobile: false, screenWidth: P.w, screenHeight: P.h }, s).catch(e => console.log('metrics', e.message)); return; }
  await c.send('Emulation.setUserAgentOverride', { userAgent: UA, platform: 'Linux armv8l' }, s).catch(() => {});
  await c.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, s).catch(() => {});
  if (page) await c.send('Emulation.setDeviceMetricsOverride', { width: P.w, height: P.h, deviceScaleFactor: process.env.HOLD_DPR !== undefined ? +process.env.HOLD_DPR : P.dpr, mobile: true, screenWidth: P.w, screenHeight: P.h }, s).catch(e => console.log('metrics', e.message));
  await c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] }, s).catch(() => {});
};
c.on(m => { if (m.method === 'Target.attachedToTarget') { const sid = m.params.sessionId; (async () => { await apply(sid, false); await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sid).catch(() => {}); })(); } });
let attached = null;
for (;;) {
  const { targetInfos } = await c.send('Target.getTargets');
  const page = targetInfos.find(t => t.type === 'page' && /mobile-game|showcase|evo-games/.test(t.url));
  if (page && page.targetId !== attached) {
    const s = (await c.send('Target.attachToTarget', { targetId: page.targetId, flatten: true })).sessionId;
    await apply(s, true); await c.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, s);
    attached = page.targetId; console.log('holding', P, page.url.slice(0, 60));
  }
  await sleep(1000);
}

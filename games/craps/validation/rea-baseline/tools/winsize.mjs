// node winsize.mjs W H -- set the game tab's (headless) window to W x H CSS px; persists after disconnect
import { connect } from './cdp.mjs';
const [w, h] = process.argv.slice(2).map(Number);
const c = await connect(); const { targetInfos } = await c.send('Target.getTargets');
const t = targetInfos.find(t => t.type === 'page' && /mobile-game|evo-games|showcase/.test(t.url)) || targetInfos.find(t => t.type === 'page');
const { windowId, bounds } = await c.send('Browser.getWindowForTarget', { targetId: t.targetId });
await c.send('Browser.setWindowBounds', { windowId, bounds: { width: w, height: h } });
console.log('window', windowId, 'was', JSON.stringify(bounds), 'now', w, h); c.close(); process.exit(0);

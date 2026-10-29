// node winsize.mjs W H -- set every page window of this browser to W x H DIP (persists across CDP sessions)
import { connect } from './cdp.mjs';
const [W, H] = process.argv.slice(2).map(Number);
const c = await connect();
const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos.filter(t => t.type === 'page')) {
  const { windowId } = await c.send('Browser.getWindowForTarget', { targetId: t.targetId });
  await c.send('Browser.setWindowBounds', { windowId, bounds: { windowState: 'normal' } }).catch(() => {});
  await c.send('Browser.setWindowBounds', { windowId, bounds: { width: W, height: H } });
  console.log(t.url.slice(0, 50), windowId, JSON.stringify((await c.send('Browser.getWindowBounds', { windowId })).bounds));
}
c.close(); process.exit(0);

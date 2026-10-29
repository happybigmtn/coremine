// Run one capture child (lookdev/still.mjs) and time its still from the SPIN anchor t0 (epoch ms).
// The child prints "SHOT_EPOCH <epoch ms>" when Page.captureScreenshot returns; that, not the launch
// time, is the still's time. ms is null when the child reports no shot (failed capture).
import { execFile } from 'node:child_process';
import { epoch } from './cdp.mjs';
export function runStill(script, args, env, t0) {
  const requested = epoch();
  return new Promise(r => execFile(process.execPath, [script, ...args], { env: { ...process.env, ...env } }, (e, so) => {
    const m = /^SHOT_EPOCH (\d+(?:\.\d+)?)$/m.exec(so || '');
    r({ ms: m ? Math.round(+m[1] - t0) : null, requested_ms: Math.round(requested - t0), stdout: so || '', error: e ? e.message : null });
  }));
}

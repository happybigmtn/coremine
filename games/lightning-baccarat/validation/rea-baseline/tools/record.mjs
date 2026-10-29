// node record.mjs OUTDIR SECONDS ACTIONS_JSON [--no-video]
// Installs the read-only observer, starts a CDP screencast piped into h264 (frame i's epoch time is
// frames.json[i]) and an optional audio recording of the instance's own null sink, runs the
// attributable actions of act.mjs (page coordinates), then records until SECONDS have passed.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const [out, secs, actsJson, ...flags] = process.argv.slice(2);
const VIDEO = !flags.includes('--no-video');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const touch = !!process.env.TOUCH;
const inputs = []; const obsLog = []; const frameTimes = [];
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const drain = async () => { const d = await G.ev('window.__lb.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
let fa = null;
if (process.env.AUDIO_SINK) fa = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
const audioStart = epoch();
let ff = null; const scTimes = [];
const W = +(process.env.SC_W || 1440), H = +(process.env.SC_H || 900);
if (VIDEO) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '24', '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch() });
      ff.stdin.write(Buffer.from(m.params.data, 'base64'));
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: W, maxHeight: H, everyNthFrame: 1 }, G.s);
}
const t0 = epoch();
for (const a of JSON.parse(actsJson)) {
  const t = epoch();
  if (a.click) await mouse(c, G.s, a.click[0], a.click[1], { hold: a.hold, touch });
  else if (a.move) await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a.move[0], y: a.move[1] }, G.s);
  else if (a.key) { await c.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk || 0 }, G.s); await sleep(50); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: a.key, code: a.code || a.key, windowsVirtualKeyCode: a.vk || 0 }, G.s); }
  else if (a.wait) await sleep(a.wait);
  else if (a.shot) await screenshot(c, G.s, path.join(out, a.shot), fs);
  inputs.push({ t, ...a });
  if (!a.wait) await sleep(a.gap ?? 350);
}
while (epoch() - t0 < +secs * 1000) { await sleep(1000); await drain(); }
if (VIDEO) { await c.send('Page.stopScreencast', {}, G.s); await sleep(400); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
await drain(); await G.ev('window.__lb.stop()');
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ inputs, obsLog, frameTimes, audioStart }, null, 0));
if (VIDEO) await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done', obsLog.length, 'obs', scTimes.length, 'frames');
c.close(); process.exit(0);

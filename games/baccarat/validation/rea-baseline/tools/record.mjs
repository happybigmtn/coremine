// node record.mjs OUTDIR [--sc WxH] -- ACTIONS...   (actions: click X Y | hover X Y | key K | wait MS | shot NAME | mark LABEL)
// Records a CDP screencast (frames.json = per-frame compositor epoch ms) and the read-only DOM observer log
// while the companion driver performs ACTIONS; every input is logged with its epoch time.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
const argv = process.argv.slice(2); const out = argv[0]; const dd = argv.indexOf('--');
const opts = argv.slice(1, dd); const acts = argv.slice(dd + 1);
const scArg = opts.includes('--sc') ? opts[opts.indexOf('--sc') + 1].split('x').map(Number) : [1440, 900];
const touch = opts.includes('--touch');
await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
const inputs = []; const obsLog = []; const frameTimes = []; const scTimes = [];
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const drain = async () => { const d = await G.ev('window.__bac.drain()', 20000); obsLog.push(...d.log); frameTimes.push(...d.ft); };
let ff = null;
if (!opts.includes('--no-video')) {
  ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'h264_nvenc', '-preset', 'p4', '-bf', '0', '-rc', 'vbr', '-cq', '24', '-g', '120', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
  c.on(m => {
    if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) {
      c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {});
      scTimes.push({ ts: m.params.metadata.timestamp * 1000, rx: epoch() });
      ff.stdin.write(Buffer.from(m.params.data, 'base64'));
    }
  });
  await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: scArg[0], maxHeight: scArg[1], everyNthFrame: 1 }, G.s);
  await sleep(400);
}
let audio = null;
if (process.env.AUDIO_SINK) {
  audio = spawn('ffmpeg', ['-v', 'error', '-thread_queue_size', '1024', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
  inputs.push({ t: epoch(), label: 'audio-start' });
}
for (let i = 0; i < acts.length;) {
  const op = acts[i++];
  if (op === 'click' || op === 'hover') {
    const x = +acts[i++], y = +acts[i++]; inputs.push({ t: epoch(), label: op, x, y });
    if (op === 'click') await mouse(c, G.s, x, y, { touch }); else await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, G.s);
  } else if (op === 'hold') { const x = +acts[i++], y = +acts[i++], ms = +acts[i++]; inputs.push({ t: epoch(), label: 'hold', x, y, ms }); await mouse(c, G.s, x, y, { touch, hold: ms });
  } else if (op === 'key') { const k = acts[i++]; inputs.push({ t: epoch(), label: 'key', k });
    const code = k === ' ' ? 'Space' : /^[0-9]$/.test(k) ? 'Digit' + k : k.length === 1 ? 'Key' + k.toUpperCase() : k;
    const vk = k === ' ' ? 32 : k === 'Escape' ? 27 : k === 'Enter' ? 13 : k === 'Backspace' ? 8 : k.toUpperCase().charCodeAt(0);
    await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, windowsVirtualKeyCode: vk, text: k.length === 1 ? k : undefined }, G.s);
    await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk }, G.s);
  } else if (op === 'wait') { await sleep(+acts[i++]); await drain(); }
  else if (op === 'shot') { const n = acts[i++]; inputs.push({ t: epoch(), label: 'shot', n }); await screenshot(c, G.s, path.join(out, n + '.png'), fs); }
  else if (op === 'mark') inputs.push({ t: epoch(), label: 'mark', v: acts[i++] });
}
if (ff) { await c.send('Page.stopScreencast', {}, G.s); await sleep(400); ff.stdin.end(); await new Promise(r => ff.on('close', r)); }
if (audio) { audio.stdin.write('q'); await new Promise(r => { audio.on('close', r); setTimeout(() => audio.kill('SIGINT'), 3000); }); }
await drain();
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ opts, acts, inputs, obsLog, frameTimes }));
await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('frames', scTimes.length, 'log', obsLog.length);
c.close(); process.exit(0);

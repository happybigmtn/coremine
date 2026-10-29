// node grammar.mjs OUTDIR -- desktop interaction-grammar session: a scripted list of inputs (mouse, hover,
// keyboard, long press) against the public demo, with the read-only observer, a screencast, audio from
// AUDIO_SINK and a still after each step. Inputs only; it never mutates game state, timers or responses.
import fs from 'node:fs/promises'; import path from 'node:path'; import { spawn } from 'node:child_process';
import { connect, attachGame, mouse, sleep, epoch, screenshot } from './cdp.mjs';
import { emulate } from './cdp.mjs';
const [out, only] = process.argv.slice(2); await fs.mkdir(out, { recursive: true });
const c = await connect(); const G = await attachGame(c);
await emulate(c, [G.s], process.env.EMU || '');
await G.ev(await fs.readFile(new URL('./observer.js', import.meta.url), 'utf8'));
const steps = []; let n = 0;
const P = async (x, y) => { G.off = await G.offset(); return [x + G.off.x, y + G.off.y]; };
const role = (r) => G.ev(`(()=>{const e=[...document.querySelectorAll('[data-role="${r}"]')].find(e=>{const b=e.getBoundingClientRect();return b.width>0&&b.height>0&&b.right>0&&b.left<innerWidth});if(!e)return null;const b=e.getBoundingClientRect();return [b.x+b.width/2,b.y+b.height/2]})()`);
const probe = () => G.ev(`(()=>{const v=s=>{const e=document.querySelector('[data-role='+s+']');return e?(e.innerText||'').replace(/[\\u2066-\\u2069\\u202f]/g,'').replace(/\\s+/g,' ').trim().slice(0,120):null};const tips=[...document.querySelectorAll('[data-role*=tooltip],[class*=ooltip]')].filter(e=>e.getBoundingClientRect().width>0&&(e.innerText||'').trim()).map(e=>(e.dataset.role||'')+':'+e.innerText.replace(/\\s+/g,' ').trim().slice(0,100));return {balance:v('balance-label-value'),total:v('total-bet-label-value'),deal:v('spin-button-label'),tips:[...new Set(tips)].slice(0,6),toast:v('toast-drawer'),bubble:v('onboarding-bubble-container'),count:v('gameCount')}})()`);
const step = async (label, fn, wait = 900) => {
  const t = epoch(); await fn(); await sleep(wait);
  const file = `${String(++n).padStart(2, '0')}-${label.replace(/[^a-z0-9]+/gi, '-').toLowerCase()}.png`;
  await screenshot(c, G.s, path.join(out, file), fs);
  const p = await probe(); steps.push({ n, label, t, still: file, ...p }); console.log(n, label, JSON.stringify(p).slice(0, 220));
};
const click = async (x, y, o) => { const [a, b] = await P(x, y); await mouse(c, G.s, a, b, o); };
const clickRole = async (r, o) => { const p = await role(r); if (!p) { console.log('no role', r); return; } await click(p[0], p[1], o); };
const hover = async (x, y) => { const [a, b] = await P(x, y); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a, y: b }, G.s); };
const hoverRole = async (r) => { const p = await role(r); if (p) await hover(p[0], p[1]); else console.log('no role', r); };
const key = async (k, code, vk, hold = 0, mods = 0) => { await c.send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, windowsVirtualKeyCode: vk, modifiers: mods }, G.s); await sleep(hold || 60); await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk, modifiers: mods }, G.s); };
let fa = null, ff = null; const scTimes = [];
if (process.env.AUDIO_SINK) fa = spawn('ffmpeg', ['-v', 'error', '-f', 'pulse', '-i', process.env.AUDIO_SINK + '.monitor', '-copyts', '-c:a', 'flac', '-y', '-f', 'matroska', path.join(out, 'audio.mka')], { stdio: ['pipe', 'ignore', 'inherit'] });
ff = spawn('ffmpeg', ['-v', 'error', '-f', 'image2pipe', '-c:v', 'mjpeg', '-framerate', '60', '-i', '-', '-c:v', 'h264_nvenc', '-preset', 'p4', '-cq', '24', '-fps_mode', 'passthrough', '-y', path.join(out, 'screencast.mkv')], { stdio: ['pipe', 'ignore', 'inherit'] });
c.on(m => { if (m.method === 'Page.screencastFrame' && m.sessionId === G.s) { c.send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, G.s).catch(() => {}); scTimes.push({ ts: m.params.metadata.timestamp * 1000 }); ff.stdin.write(Buffer.from(m.params.data, 'base64')); } });
await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: 1440, maxHeight: 900 }, G.s);
const B = { dragon: [380, 575], tiger: [1060, 575], tie: [720, 500], suited: [720, 575] };
const S = {
  grammar: async () => {
    await step('idle', async () => {}, 300);
    await step('hover-dragon-spot', () => hover(...B.dragon), 1200);
    await step('hover-suited-spot', () => hover(...B.suited), 1200);
    await step('hover-deal-no-bet', () => hoverRole('spin-button'), 1200);
    await step('click-deal-no-bet', () => clickRole('spin-button'), 900);
    await step('hover-undo', () => hoverRole('undo-button'), 1200);
    await step('hover-double', () => hoverRole('double-button'), 1200);
    await step('hover-free-hand', () => hoverRole('play-free-game-button'), 1200);
    await step('hover-clear-roads', () => hoverRole('clear-table-button'), 1200);
    await step('hover-dragon-probe', () => hoverRole('Dragon'), 1200);
    await step('hover-game-count', () => hoverRole('gameCount'), 1200);
    await step('hover-big-road', () => hoverRole('Big-road'), 1200);
    await step('key-3-select-chip-2', () => key('3', 'Digit3', 51), 700);
    await step('place-dragon-2', () => click(...B.dragon), 900);
    await step('place-dragon-again', () => click(...B.dragon), 900);
    await step('double', () => clickRole('double-button'), 1100);
    await step('undo-click', () => clickRole('undo-button'), 900);
    await step('key-backspace-undo', () => key('Backspace', 'Backspace', 8), 900);
    await step('place-tiger-2', () => click(...B.tiger), 900);
    await step('place-tie-2', () => click(...B.tie), 900);
    await step('key-backspace-long-undo-all', () => key('Backspace', 'Backspace', 8, 900), 1200);
    await step('key-6-select-chip-100', () => key('6', 'Digit6', 54), 700);
    for (let i = 1; i <= 6; i++) await step(`suited-tie-100-x${i}`, () => click(...B.suited), 900);
    await step('hover-suited-at-limit', () => hover(...B.suited), 1200);
    await step('ctrl-z-undo', () => key('z', 'KeyZ', 90, 0, 2), 900);
    await step('key-backspace-long-undo-all-2', () => key('Backspace', 'Backspace', 8, 900), 1200);
    await step('key-2-select-chip-1', () => key('2', 'Digit2', 50), 700);
    await step('place-dragon-1', () => click(...B.dragon), 900);
    await step('space-deal', () => key(' ', 'Space', 32), 7000);
    await step('space-rebet', () => key(' ', 'Space', 32), 1500);
    await step('space-deal-after-rebet', () => key(' ', 'Space', 32), 7000);
    await step('drag-placed-chip-dragon-to-tiger', async () => { const [a, b] = await P(...B.dragon); const [x, y] = await P(...B.tiger);
      await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a, y: b }, G.s); await c.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: a, y: b, button: 'left', buttons: 1, clickCount: 1 }, G.s);
      for (let k = 1; k <= 30; k++) { await sleep(16); await c.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a + (x - a) * k / 30, y: b + (y - b) * k / 30, button: 'left', buttons: 1 }, G.s); }
      await c.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 }, G.s); }, 1200);
    await step('key-backspace-long-undo-all-3', () => key('Backspace', 'Backspace', 8, 900), 1200);
  },
  wake: async () => {
    await step('inactivity-paused', async () => {}, 200);
    await step('resume-play-button', () => clickRole('play-button'), 2500);
  },
  hovers: async () => {
    await step('hover-dragon-spot', () => hover(...B.dragon), 1200);
    await step('hover-tie-spot', () => hover(...B.tie), 1200);
    await step('hover-deal', () => hoverRole('spin-button'), 1200);
    await step('hover-undo', () => hoverRole('undo-button'), 1200);
    await step('hover-double', () => hoverRole('double-button'), 1200);
    await step('hover-free-hand', () => hoverRole('play-free-game-button'), 1200);
    await step('hover-clear-roads', () => hoverRole('clear-table-button'), 1200);
    await step('hover-dragon-probe', () => hoverRole('Dragon'), 1200);
    await step('hover-game-count', () => hoverRole('gameCount'), 1200);
    await step('hover-big-road', () => hoverRole('Big-road'), 1200);
    await step('hover-chip-25', () => hover(814, 757), 1200);
    await step('key-backspace-long-clear', () => key('Backspace', 'Backspace', 8, 1500), 1200);
    await step('click-deal-no-bet', () => clickRole('spin-button'), 900);
    await step('key-3-select-chip-2', () => key('3', 'Digit3', 51), 700);
    await step('place-dragon-2', () => click(...B.dragon), 900);
    await step('space-with-book', () => key(' ', 'Space', 32), 7000);
    await step('space-after-round', () => key(' ', 'Space', 32), 1500);
  },
  shuffle: async () => {  // broom = shuffle shoe: no input until the cut completes on its own timer
    await step('before-broom', async () => {}, 200);
    await step('press-broom', () => clickRole('clear-table-button'), 300);
    for (let i = 0; i < 64; i++) await step(`auto-${String(i).padStart(2, '0')}`, async () => {}, 500);
  },
  shuffleskip: async () => {  // broom, then SKIP (a 3D control at the felt centre) 2 s in
    await step('press-broom-2', () => clickRole('clear-table-button'), 2000);
    await step('press-skip', () => click(720, 468), 300);
    for (let i = 0; i < 40; i++) await step(`skip-${String(i).padStart(2, '0')}`, async () => {}, 500);
  },
  probes: async () => {
    await step('click-dragon-probe', () => clickRole('Dragon'), 1500);
    await step('click-tiger-probe', () => clickRole('Tiger'), 1500);
    await step('click-big-road', () => clickRole('Big-road'), 1500);
    await step('click-big-road-again', () => clickRole('Big-road'), 1500);
    await step('click-bead-road', () => clickRole('Bead-road'), 1500);
    await step('click-bead-road-again', () => clickRole('Bead-road'), 1500);
  },
  clear: async () => {
    for (let k = 0; k < 40 && !(await role('clear-table-button')); k++) await sleep(500);
    await step('before-clear', async () => {}, 200);
    await step('click-clear-roads', () => clickRole('clear-table-button'), 1500);
    for (let i = 0; i < 24; i++) await step(`shuffle-t${i}`, async () => {}, 1000);
  },
};
for (const k of (only || 'grammar').split(',')) await S[k]();
await c.send('Page.stopScreencast', {}, G.s); await sleep(400); ff.stdin.end(); await new Promise(r => ff.on('close', r));
if (fa) { fa.stdin.write('q'); await new Promise(r => { fa.on('close', r); setTimeout(() => fa.kill('SIGINT'), 3000); }); }
const d = await G.ev('window.__dtrea.drain()', 20000);
await fs.writeFile(path.join(out, 'session.json'), JSON.stringify({ steps, obsLog: d.log, frameTimes: d.ft }, null, 0));
await fs.writeFile(path.join(out, 'frames.json'), JSON.stringify(scTimes));
console.log('done', steps.length); c.close(); process.exit(0);

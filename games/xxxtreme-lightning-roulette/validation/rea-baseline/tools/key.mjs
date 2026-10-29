// node key.mjs KEY CODE VK [repeat]  -- full keyDown/char/keyUp on the game page (focus already in the game frame)
import { connect, attachGame, sleep } from './cdp.mjs';
const [key, code, vk, n = '1'] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
for (let i = 0; i < +n; i++) {
  await c.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, code, windowsVirtualKeyCode: +vk, nativeVirtualKeyCode: +vk }, G.s);
  if (key.length === 1) await c.send('Input.dispatchKeyEvent', { type: 'char', key, code, text: key, unmodifiedText: key, windowsVirtualKeyCode: +vk }, G.s);
  await sleep(60);
  await c.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: +vk, nativeVirtualKeyCode: +vk }, G.s);
  await sleep(700);
}
console.log(Date.now()); c.close(); process.exit(0);

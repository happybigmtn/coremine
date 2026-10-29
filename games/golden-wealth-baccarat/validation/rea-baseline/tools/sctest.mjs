// node sctest.mjs OUT.jpg MAXW MAXH -- save one screencast frame (checks what the recorder sees)
import fs from 'node:fs/promises';
import { connect, attachGame, sleep } from './cdp.mjs';
const [out, w, h] = process.argv.slice(2);
const c = await connect(); const G = await attachGame(c);
let done = false;
c.on(async m => { if (m.method === 'Page.screencastFrame' && !done) { done = true; await fs.writeFile(out, Buffer.from(m.params.data, 'base64')); console.log(JSON.stringify(m.params.metadata)); } });
await c.send('Page.startScreencast', { format: 'jpeg', quality: 80, maxWidth: +w, maxHeight: +h }, G.s);
await sleep(1500); await c.send('Page.stopScreencast', {}, G.s); c.close(); process.exit(0);

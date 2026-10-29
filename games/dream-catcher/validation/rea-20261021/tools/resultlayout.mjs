// node resultlayout.mjs OUT_PREFIX -- after a SPIN already sent, wait for the YOU WIN message and record the layout
// (layout.mjs's record) at its first visible frame + 400 ms. Read-only.
import { connect, attachGame, sleep } from './cdp.mjs';
import { execFileSync } from 'node:child_process';
const c = await connect(); const G = await attachGame(c);
const t0 = Date.now();
while (Date.now() - t0 < 60000) { const v = await G.ev(`!![...document.querySelectorAll('[data-role=winning-message-wrapper]')].find(e=>e.getBoundingClientRect().width>0)`); if (v) break; await sleep(60); }
await sleep(400); c.close();
execFileSync('node', [new URL('./layout.mjs', import.meta.url).pathname, process.argv[2]], { stdio: 'inherit', env: process.env });
process.exit(0);

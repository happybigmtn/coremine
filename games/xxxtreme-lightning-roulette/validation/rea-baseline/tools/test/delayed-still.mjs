// Fake capture child for still-time.test.mjs: waits like lookdev/game.mjs + still.mjs, then "captures".
import { epoch } from '../cdp.mjs';
await new Promise(r => setTimeout(r, Number(process.env.DELAY_MS || 700)));
console.log(`fake ${process.argv[3]} ok`);
if (!process.env.NO_STAMP) console.log(`SHOT_EPOCH ${epoch()}`);

// node q.mjs -- list all CDP targets (type, attached, url without query/hash)
import { connect } from './cdp.mjs';
const c = await connect(); const { targetInfos } = await c.send('Target.getTargets');
for (const t of targetInfos) console.log(t.type, t.attached, t.url.replace(/[?#].*/, '').slice(0, 120));
c.close(); process.exit(0);

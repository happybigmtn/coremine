// Dragon Tiger REA read-only DOM observer (adapted from CM-36's observer.js), injected into the game's
// execution context. Every animation frame it records the frame's epoch time and, on change only:
// the visible data-role set (every 3rd frame, noise roles dropped), wallet texts, the DEAL button's
// label and effective opacity, and the effective opacity/top-left of the watched result and control
// elements. It never writes to the game's DOM or state.
(() => {
  if (window.__dtrea) { cancelAnimationFrame(window.__dtrea.raf); delete window.__dtrea; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__dtrea = o;
  const eff = (e) => {
    let op = 1; let n = e;
    for (let i = 0; n && n.nodeType === 1 && i < 14; i++, n = n.parentElement) {
      const cs = getComputedStyle(n);
      if (cs.display === 'none' || cs.visibility === 'hidden') return 0;
      op *= +cs.opacity;
    }
    return op;
  };
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const WATCH = (window.__dtreaWatch || ['spin-button', 'undo-button', 'double-button', 'repeat-button', 'winning-message-wrapper',
    'win-message', 'game-result', 'total-bet-label', 'chip-stack-wrapper', 'bottom-right-corner', 'Bead-road', 'Big-road']);
  const NOISE = /^(roadItem|title$|payout$|min-max$|bet-limits|icon-wrapper|button-content|base-border|mid-border-base|mid-fill|button-label|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|scrollable|svg|path|animated-element-container|spin-button-)/;
  // Directional isolates (U+2066-2069) go; every whitespace run, U+202F included, becomes one space
  // (DT-19: the earlier class also deleted ordinary spaces, so 'DRAGON YOU WIN' lost its word breaks).
  const clean = (s) => s.replace(/[\u2066-\u2069]/g, '').replace(/\s+/g, ' ').trim();
  o.clean = clean;
  const txt = (sel) => { const e = sel.split('|').map(x => document.querySelector(`[data-role=${x}]`)).find(Boolean); return e ? clean(e.innerText || '') : null; };
  let fn = 0; const cache = {};
  const watched = (w) => {
    let e = cache[w];
    if (!e || !e.isConnected || fn % 30 === 0) { e = [...document.querySelectorAll(`[data-role="${w}"]`)].find(x => onScreen(x.getBoundingClientRect())) || null; cache[w] = e; }
    return e;
  };
  const sample = () => {
    fn++;
    const cur = {};
    if (fn % 3 === 0) {
      const roles = new Set();
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role)) continue;
        if (!onScreen(e.getBoundingClientRect())) continue;
        if (eff(e) < 0.05) continue; roles.add(role);
      }
      cur.roles = [...roles].sort().join(',');
    }
    cur.balance = txt('balance-label-value|balance-value');
    cur.total = txt('total-bet-label-value|total-bet-value');
    cur.totalTitle = txt('total-bet-label-title|total-bet-title');
    cur.deal = txt('spin-button-label');
    cur.tooltip = txt('tooltip-label|tooltip');
    cur.count = txt('gameCount');
    cur.result = txt('game-result');
    cur.dwins = txt('dragonWins'); cur.twins = txt('tigerWins'); cur.ties = txt('ties');
    for (const w of WATCH) {
      const e = watched(w);
      if (!e) { cur['op:' + w] = null; continue; }
      const r = e.getBoundingClientRect();
      cur['op:' + w] = `${(Math.round(eff(e) * 20) / 20).toFixed(2)}@${Math.round(r.top)},${Math.round(r.left)}`;
    }
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__dtrea; };
  return 'installed';
})()

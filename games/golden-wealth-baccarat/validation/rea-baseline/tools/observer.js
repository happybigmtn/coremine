// Golden Wealth Baccarat read-only DOM observer (adapted from CM-36's), injected into the game's execution context.
// Every animation frame it records the frame's epoch time and, on change only, the visible
// data-role set, wallet texts, newest result, result-banner text and the effective opacity and
// top edge of the result, rebet and HUD elements. It never writes to the game's DOM or state.
(() => {
  if (window.__cm36) { cancelAnimationFrame(window.__cm36.raf); delete window.__cm36; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__cm36 = o;
  const eff = (e) => {
    let op = 1; let n = e;
    for (let i = 0; n && n.nodeType === 1 && i < 12; i++, n = n.parentElement) {
      const cs = getComputedStyle(n);
      if (cs.display === 'none' || cs.visibility === 'hidden') return 0;
      op *= +cs.opacity;
    }
    return op;
  };
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const WATCH = ['game-result-winner', 'golden-fee', 'multiplierBase', 'popup-bubble', 'spin-button', 'spin-button-label', 'spin-button-arrows', 'chip-stack-wrapper', 'roads-layout', 'total-bet-label', 'undo-button', 'double-button', 'play-free-game-button', 'clear-table-button', 'skip-cut-cards', 'balance-label', 'max-payout-amount', 'notification', 'toast'];
  const NOISE = /^(roadItem|roadItemColor|mid-|number-|recent-number$|title$|payout$|min-max$|bet-limits|icon-wrapper|button-content|base-border|button-label|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|scrollable|svg|path)/;
  const txt = (sel) => { const e = sel.split('|').map(x => document.querySelector(`[data-role=${x}]`)).find(Boolean); return e ? (e.innerText || '').replace(/[⁦-⁩ ]/g, '').replace(/\s+/g, ' ').trim() : null; };
  let fn = 0; let cache = {};
  const watched = (w) => {
    let e = cache[w];
    if (!e || !e.isConnected || fn % 30 === 0) { e = [...document.querySelectorAll(`[data-role="${w}"]`)].find(x => onScreen(x.getBoundingClientRect())) || null; cache[w] = e; }
    return e;
  };
  const sample = () => {
    fn++;
    const cur = {};
    if (fn % 6 === 0) {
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
    cur.recent = txt('gameCount'); cur.spin = txt('spin-button-label'); cur.fee = txt('multiplierBase');
    cur.tooltip = txt('tooltip-label');
    cur.win = null;
    for (const w of WATCH) {
      const e = watched(w);
      if (!e) { cur['op:' + w] = null; continue; }
      const r = e.getBoundingClientRect();
      const op = eff(e);
      cur['op:' + w] = `${(Math.round(op * 20) / 20).toFixed(2)}@${Math.round(r.top)},${Math.round(r.left)}`;
      if (w === 'game-result-winner') cur.win = op > 0.05 ? (e.innerText || '').replace(/[\u2066-\u2069\u202f]/g, '').replace(/\s+/g, ' ').trim().slice(0, 80) : null;
    }
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__cm36; };
  return 'installed';
})()

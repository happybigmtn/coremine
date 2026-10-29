// Craps REA read-only DOM observer (adapted from CM-36's observer.js), injected into the game's
// execution context. Every animation frame it records the frame's epoch time and, on change only:
// the visible data-role set (every 3rd frame), wallet texts, the newest roll-history entries,
// the ROLL button label, the winning-message texts and the effective opacity and top edge of the
// watched elements. It never writes to the game's DOM or state.
(() => {
  if (window.__crx) { cancelAnimationFrame(window.__crx.raf); delete window.__crx; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__crx = o;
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
  const WATCH = ['winning-message-wrapper', 'winning-message-content-container', 'winning-result', 'winning-total',
    'winning-message-amount-container', 'win-amount', 'spin-button', 'chip-stack', 'undo-button', 'double-button',
    'roll-history', 'my-numbers', 'craps-menu-button', 'promo-bubble-wrapper', 'disabled-ui-styles', 'mobile-roll-history', 'bubble-marquee'];
  const NOISE = /^(dice-dot|result-box$|my-number$|title$|payout$|min-max$|bet-limits|icon-wrapper|button-content|base-border|button-label|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|scrollable|svg|path|hover-effect|default-svg|chip-value|chip$)/;
  const clean = (s) => (s || '').replace(/[⁦-⁩ ​]/g, '').replace(/\s+/g, ' ').trim();
  const txt = (sel) => { const e = sel.split('|').map(x => document.querySelector(`[data-role=${x}]`)).find(Boolean); return e ? clean(e.innerText) : null; };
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
    const rb = [...document.querySelectorAll('[data-role=results] [data-role=result-box]')].slice(0, 3).map(e => clean(e.innerText));
    cur.recent = rb.join(' ');
    cur.dice = [...document.querySelectorAll('[data-role=roll-history] [data-role^=dice-dot]')].length;
    cur.spinLabel = txt('spin-button-label');
    const sb = document.querySelector('[data-role=spin-button]');
    cur.spinState = sb ? [sb.getAttribute('data-state'), sb.disabled, sb.className.toString().slice(0, 60)].join('|') : null;
    cur.tooltip = txt('tooltip-label');
    for (const w of WATCH) {
      const e = watched(w);
      if (!e) { cur['op:' + w] = null; continue; }
      const r = e.getBoundingClientRect();
      const op = eff(e);
      cur['op:' + w] = `${(Math.round(op * 20) / 20).toFixed(2)}@${Math.round(r.top)},${Math.round(r.left)},${Math.round(r.width)}`;
    }
    const wm = watched('winning-message-wrapper');
    cur.win = wm && eff(wm) > 0.05 ? clean(wm.innerText).slice(0, 80) : null;
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__crx; };
  return 'installed';
})()

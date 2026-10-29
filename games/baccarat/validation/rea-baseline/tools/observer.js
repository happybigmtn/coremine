// games-baccarat-rea read-only DOM observer, injected into the game's execution context.
// Every animation frame it records the frame's epoch time and, on change only, the visible
// data-role set, the wallet texts, the DEAL/REBET button label, the scores, and the text, effective
// opacity and box of every visible element whose data-role looks like a result, win, score, message,
// toast or timer. It never writes to the game's DOM or state.
// Revised 2026-10-22 (Codex reviews of cbe88eec, be31aa13): elements are discovered, sampled and
// noticed gone on every frame. The version the 2026-10-21 campaign ran (commit 1d75e14d) did so only
// every twelfth frame (every second for sampling), so its DOM appear/leave beats can be up to eleven
// frames late; aggregate.py widens those rows by that sampling uncertainty.
(() => {
  if (window.__bac) { cancelAnimationFrame(window.__bac.raf); delete window.__bac; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__bac = o;
  const eff = (e) => {
    let op = 1; let n = e;
    for (let i = 0; n && n.nodeType === 1 && i < 9; i++, n = n.parentElement) {
      const cs = getComputedStyle(n);
      if (cs.display === 'none' || cs.visibility === 'hidden') return 0;
      op *= +cs.opacity;
    }
    return op;
  };
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const NOISE = /^(roadItem|roadItemColor|button-content|base-border|mid-border-base|mid-fill|icon-wrapper|svg|path|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|scrollable|scrollable-wrapper|tooltips-container|animated-element-container)$/;
  const WATCH = /(tooltip|error|warn|max|insufficient|undo|win|result|score|message|toast|timer|countdown|notification|banner|payout|natural|winner|hand|card|deal|rebet|repeat|double|undo|bets-closed|place-your-bets|shuffle|cut|burn)/i;
  const clean = (s) => (s || '').replace(/[⁦-⁩  ]/g, ' ').replace(/\s+/g, ' ').trim();
  const txt = (roles) => { const e = roles.split('|').flatMap(role => [...document.querySelectorAll(`[data-role="${role}"]`)]).find(x => onScreen(x.getBoundingClientRect())); return e ? clean(e.innerText) : null; };
  let fn = 0; let watched = [];
  const sample = () => {
    fn++;
    const cur = {};
    {
      const roles = new Set(); const w = [];
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role)) continue;
        const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
        const op = eff(e); if (op < 0.05) continue; roles.add(role);
        if (WATCH.test(role)) w.push(e);
      }
      cur.roles = [...roles].sort().join(',');
      watched = w;
    }
    cur.balance = txt('balance-label-value|balance-value');
    cur.total = txt('total-bet-label-value|total-bet-value');
    cur.totalTitle = txt('total-bet-label-title|total-bet-title');
    cur.button = txt('spin-button-label');
    const seen = {};
    for (const e of watched) {
      if (!e.isConnected) continue;
      const role = e.dataset.role; if (seen[role]) continue; seen[role] = 1;
      const r = e.getBoundingClientRect(); const op = eff(e);
      cur['w:' + role] = `${(Math.round(op * 20) / 20).toFixed(2)}@${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.width)}x${Math.round(r.height)}|${clean(e.innerText).slice(0, 60)}`;
    }
    for (const k in o.last) if (k.startsWith('w:') && !(k in cur) && o.last[k] !== null) cur[k] = null;
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k] && !(cur[k] === undefined)) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__bac; };
  return 'installed';
})()

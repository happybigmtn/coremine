// Dream Catcher REA read-only DOM observer, injected into the game's execution context (adapted from CM-36).
// Every animation frame it records the frame's epoch time and, on change only: the visible data-role set
// (every third frame), wallet texts, status text, the newest history item, SPIN label, and the text and
// effective opacity of any visible element whose role names a result, win, multiplier, payout or timer.
// It never writes to the game's DOM or state.
(() => {
  if (window.__dc) { cancelAnimationFrame(window.__dc.raf); delete window.__dc; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__dc = o;
  const eff = (e) => { let op = 1; let n = e; for (let i = 0; n && n.nodeType === 1 && i < 14; i++, n = n.parentElement) { const cs = getComputedStyle(n); if (cs.display === 'none' || cs.visibility === 'hidden') return 0; op *= +cs.opacity; } return op; };
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const clean = (s) => (s || '').replace(/[⁦-⁩  ]/g, ' ').replace(/\s+/g, ' ').trim();
  const NOISE = /^(svg|path|button-content|base-border|mid-border-base|mid-fill|icon-wrapper|hover-effect|default-svg|chip-value|title|min-max|payout|bet-limits_betKey|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|animated-element-container|spin-button-(rim|stroke|arrows|label|reactive-wrapper|glow-animation)|history-statistic-item.*)$/;
  const HOT = /win|result|multipl|payout|timer|countdown|status|toast|message|notification|bonus|spin-button$|lost|collect/i;
  const txt = (sel) => { const e = sel.split('|').map(x => document.querySelector(`[data-role=${x}]`)).find(Boolean); return e ? clean(e.innerText) : null; };
  let fn = 0;
  const sample = () => {
    fn++;
    const cur = {};
    if (fn % 3 === 0) {
      const roles = new Set(); const hot = [];
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role)) continue;
        const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
        const op = eff(e); if (op < 0.05) continue; roles.add(role);
        if (HOT.test(role)) hot.push(`${role}=${clean(e.innerText).slice(0, 60)}@${(Math.round(op * 10) / 10).toFixed(1)}`);
      }
      cur.roles = [...roles].sort().join(',');
      cur.hot = hot.sort().join(' | ');
    }
    cur.balance = txt('balance-label-value|balance-value');
    cur.total = txt('total-bet-label-value|total-bet-value');
    cur.totalTitle = txt('total-bet-label-title|total-bet-title');
    cur.status = txt('status-text');
    const h = document.querySelector('[data-role=history-statistic-row]');
    cur.recent = h ? [...h.children].slice(0, 4).map(e => clean(e.innerText)).join(' ').slice(0, 24) : null;
    cur.spin = txt('spin-button-label');
    const g = document.querySelector('[data-role=betting-grid-container]');
    if (g) { const r = g.getBoundingClientRect(); cur.grid = `${Math.round(r.x)},${Math.round(r.y)},${Math.round(r.width)},${Math.round(r.height)}@${(Math.round(eff(g) * 10) / 10).toFixed(1)}`; } else cur.grid = null;
    const m = [...document.querySelectorAll('[data-role*=multiplier]')].filter(e => onScreen(e.getBoundingClientRect()) && eff(e) > 0.05).map(e => e.dataset.role + '=' + clean(e.innerText).slice(0, 30));
    cur.mult = m.length ? m.join(' | ') : null;
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__dc; };
  return 'installed';
})()

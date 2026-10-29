// Read-only DOM observer for the blackjack game frame (adapted from CM-36's observer.js).
// Every animation frame: frame epoch time; on change only: visible data-role set (every 3rd frame),
// wallet texts, status texts, decision-button set, and the effective opacity of watched elements.
// It never writes to the game's DOM or state.
(() => {
  if (window.__bj) { cancelAnimationFrame(window.__bj.raf); delete window.__bj; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__bj = o;
  const eff = (e) => { let op = 1; let n = e; for (let i = 0; n && n.nodeType === 1 && i < 14; i++, n = n.parentElement) { const cs = getComputedStyle(n); if (cs.display === 'none' || cs.visibility === 'hidden') return 0; op *= +cs.opacity; } return op; };
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const NOISE = /^(svg|path|icon|button-content|base-border|mid-border-base|mid-fill|button-label|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|scrollable|animated-element-container|spin-button-(rim|stroke|reactive-wrapper|cards|label)|game-3D-canvas.*|onboarding-bubble-container|desktop-drawer-container|draggable-root-container|position-container)$/;
  const clean = (s) => (s || '').replace(/[⁦-⁩  ]/g, ' ').replace(/\s+/g, ' ').trim();
  const txt = (sel) => { const e = sel.split('|').map(x => document.querySelector(`[data-role=${x}]`)).find(Boolean); return e ? clean(e.innerText) : null; };
  let fn = 0;
  const sample = () => {
    fn++;
    const cur = {};
    if (fn % 3 === 0) {
      const roles = new Map(); const stat = []; const btns = [];
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role)) continue;
        const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
        const op = eff(e); if (op < 0.05) continue;
        roles.set(role, (roles.get(role) || 0) + 1);
        if (role === 'status') stat.push(clean(e.innerText) + '@' + (Math.round(op * 10) / 10));
      }
      for (const b of document.querySelectorAll('button')) { const r = b.getBoundingClientRect(); if (!onScreen(r) || eff(b) < 0.05) continue; const t = clean(b.innerText); if (t) btns.push(t + (b.disabled ? '(x)' : '')); }
      cur.roles = [...roles.keys()].sort().join(',');
      const sc = []; for (const e of document.querySelectorAll('[data-role=hand-maker]')) { const r = e.getBoundingClientRect(); if (!onScreen(r) || eff(e) < 0.05) continue; sc.push(clean(e.innerText) + '@' + 10 * Math.round((r.x + r.width / 2) / 10) + ',' + 10 * Math.round((r.y + r.height / 2) / 10)); }
      cur.scores = sc.join(' ');
      const wm = document.querySelector('[data-role=winning-message-wrapper]'); cur.win = wm && onScreen(wm.getBoundingClientRect()) && eff(wm) > 0.05 ? clean(wm.innerText).slice(0, 40) + '@' + (Math.round(eff(wm) * 10) / 10) : null;
      const tips = []; for (const e of document.querySelectorAll('[data-role*=tooltip],[data-role*=notification],[data-role*=toast],[data-role*=message]')) { const r = e.getBoundingClientRect(); if (!onScreen(r) || eff(e) < 0.05) continue; const t = clean(e.innerText); if (t) tips.push(e.dataset.role + ':' + t.slice(0, 60)); }
      cur.msgs = [...new Set(tips)].join(' | ');
      cur.status = stat.join(' | ');
      cur.buttons = btns.join(',');
    }
    { const bp = []; for (const e of document.querySelectorAll('[data-role=hand-maker]')) { const r = e.getBoundingClientRect(); if (r.width > 0) bp.push(Math.round(r.x + r.width / 2) + ',' + Math.round(r.y + r.height / 2) + ',' + Math.round(r.width)); } cur.bpos = bp.join(' '); }
    cur.balance = txt('balance-label-value|balance-value');
    cur.total = txt('total-bet-label-value|total-bet-value');
    cur.spin = txt('spin-button-label');
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__bj; };
  return 'installed';
})()

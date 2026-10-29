// games-local LBJ read-only DOM observer (adapted from CM-36's), injected into the game's execution context.
// Every animation frame it records the frame's epoch time. On change only, it records:
//  - the wallet texts (balance, total bet) and the DEAL/REBET button label,
//  - every visible "status" message with its effective opacity (PLACE YOUR BETS, MAKE YOUR DECISION, ...),
//  - every hand marker's score text and screen position (the player's and dealer's totals),
//  - the visible decision buttons (hit/stand/double/split/insurance...) and whether each looks disabled,
//  - every third frame, the visible data-role set with short texts (noise roles excluded).
// It never writes to the game's DOM or state and patches nothing.
(() => {
  if (window.__lbj) { cancelAnimationFrame(window.__lbj.raf); delete window.__lbj; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__lbj = o;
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
  const clean = (s) => (s || '').replace(/[⁦-⁩  ]/g, '').replace(/\s+/g, ' ').trim();
  const NOISE = /^(button-content|base-border|mid-|icon-wrapper|top-corner|title$|payout$|limits$|bet-limits|scrollable|speaker|cross|first-stripe|second-stripe|pulsing|tooltips-container|onboarding-bubble-container|desktop-drawer-container|game-3D|svg|path|animated-element-container|spin-button-(rim|stroke|reactive|glow|cards|arrows)|button$|status-gradient|top-left-corner|top-right-corner|bottom-left-corner|bottom-right-corner|balance-label$|balance-label-title|total-bet-label$|total-bet-label-title|total-bet-label-high|table-name|table-limits|volume-button|settings-button|help-button|fullscreen-button|bet-limits_pin)/;
  const DECISIONS = ['hit', 'stand', 'double', 'split', 'insurance', 'no-insurance', 'yes', 'no', 'even-money', 'surrender'];
  // role names differ by device: desktop balance-label-value / total-bet-label-value, phones balance-value / total-bet-value
  const txt = (roles) => { const e = roles.split('|').flatMap(role => [...document.querySelectorAll(`[data-role="${role}"]`)]).find(x => onScreen(x.getBoundingClientRect())); return e ? clean(e.innerText) : null; };
  let fn = 0;
  const sample = () => {
    fn++;
    const cur = {};
    cur.balance = txt('balance-label-value|balance-value');
    cur.total = txt('total-bet-label-value|total-bet-value');
    cur.deal = txt('spin-button-label');
    // status messages: text@opacity for each visible one
    const st = [];
    for (const e of document.querySelectorAll('[data-role="status"]')) {
      const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
      const op = eff(e); if (op < 0.02) continue;
      st.push(`${clean(e.innerText)}@${(Math.round(op * 20) / 20).toFixed(2)}`);
    }
    cur.status = st.join(' | ');
    // hand markers (player and dealer totals): text@top,left, with opacity
    const hm = [];
    for (const e of document.querySelectorAll('[data-role="hand-maker"]')) {
      const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
      const op = eff(e); if (op < 0.02) continue;
      hm.push(`${clean(e.innerText)}@${Math.round(r.top)},${Math.round(r.left)}:${(Math.round(op * 10) / 10).toFixed(1)}`);
    }
    cur.hands = hm.join(' | ');
    // decision buttons
    const dec = [];
    for (const d of DECISIONS) {
      for (const e of document.querySelectorAll(`[data-role="${d}"]`)) {
        const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
        const op = eff(e); if (op < 0.05) continue;
        const dis = e.matches('[disabled],[data-disabled="true"],[aria-disabled="true"]') || !!e.querySelector('[disabled],[data-disabled="true"]') || /disabled/i.test(e.className && e.className.baseVal !== undefined ? e.className.baseVal : e.className);
        dec.push(`${d}${dis ? '(x)' : ''}@${(Math.round(op * 10) / 10).toFixed(1)}`);
      }
    }
    cur.decisions = dec.join(',');
    if (fn % 3 === 0) {
      const roles = new Set();
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role) || role === 'status' || role === 'hand-maker' || role === 'score') continue;
        if (!onScreen(e.getBoundingClientRect())) continue;
        if (eff(e) < 0.05) continue;
        const t = clean(e.innerText);
        roles.add(t && t.length <= 40 ? `${role}=${t}` : role);
      }
      cur.roles = [...roles].sort().join(',');
    }
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__lbj; };
  return 'installed';
})()

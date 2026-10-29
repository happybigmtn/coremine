// games-mega-ball-rea read-only DOM observer (adapted from CM-36's), injected into the game frame.
// Every animation frame it records the frame's epoch time and, on change only: the visible data-role
// set (every 2nd frame), wallet texts, the "Balls left" counter, the drawn-ball count, the Mega Ball
// (power-ball) text, the total-win / game-result / win-message / badge texts, the speed icon and the
// effective opacity of the key result and HUD elements. It never writes to the game's DOM or state.
(() => {
  if (window.__mbobs) { cancelAnimationFrame(window.__mbobs.raf); delete window.__mbobs; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__mbobs = o;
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
  const WATCH = ['bet-panel', 'rng-play-button', 'rng-repeat-button', 'cards-container', 'money-balls', 'bingo-ball',
    'expected-balls-container', 'total-win-container', 'power-ball', 'game-result', 'win-message', 'badge',
    'card-glow-effect', 'total-bet-label-highlighting', 'multiplier', 'balls-container'];
  const NOISE = /^(button-content|base-border|icon-wrapper|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|scrollable|svg|path|title|payout|min-max|bet-limits)/;
  const clean = (s) => (s || '').replace(/[⁦-⁩  ]/g, '').replace(/\s+/g, ' ').trim();
  const txt = (sel) => { const e = sel.split('|').map(x => [...document.querySelectorAll(`[data-role="${x}"]`)].find(y => onScreen(y.getBoundingClientRect()))).find(Boolean); return e && eff(e) > 0.05 ? clean(e.innerText).slice(0, 120) : null; };
  let fn = 0; const cache = {};
  const watched = (w) => {
    let e = cache[w];
    if (!e || !e.isConnected || fn % 20 === 0) { e = [...document.querySelectorAll(`[data-role="${w}"]`)].find(x => onScreen(x.getBoundingClientRect())) || null; cache[w] = e; }
    return e;
  };
  const sample = () => {
    fn++;
    const cur = {};
    if (fn % 2 === 0) {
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
    const bc = txt('balls-container');
    cur.ballsHead = bc ? bc.replace(/^(Balls left: \d+|Mega Ball|Recent Multipliers).*$/, '$1') : null;
    const mb = [...document.querySelectorAll('[data-role="money-balls"]')].find(y => onScreen(y.getBoundingClientRect()));
    cur.drawn = mb ? clean(mb.innerText).split(' ').filter(Boolean).length : null;
    cur.bingoBall = txt('bingo-ball');
    cur.powerBall = txt('power-ball');
    cur.totalWin = txt('total-win-message');
    cur.gameResult = txt('game-result');
    cur.winMessage = txt('win-message');
    cur.badge = txt('badge');
    cur.tooltip = txt('tooltip-label');
    cur.speed = [...document.querySelectorAll('[data-role="dropdown-button"] [data-role^="speed-icon-"]')].map(e => e.dataset.role).join(',') || null;
    for (const w of WATCH) {
      const e = watched(w);
      if (!e) { cur['op:' + w] = null; continue; }
      const r = e.getBoundingClientRect();
      cur['op:' + w] = `${(Math.round(eff(e) * 20) / 20).toFixed(2)}@${Math.round(r.top)},${Math.round(r.left)},${Math.round(r.width)}x${Math.round(r.height)}`;
    }
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => o.last;
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__mbobs; };
  return 'installed';
})()

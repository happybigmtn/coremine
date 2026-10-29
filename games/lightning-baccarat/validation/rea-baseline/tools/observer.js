// Lightning Baccarat REA read-only DOM observer (adapted from CM-36's), injected into the game's
// execution context. Every animation frame it records the frame's epoch time; every third frame it
// records, on change only, each visible data-role's effective opacity (0.1 steps) and short text,
// plus the wallet texts every frame. It never writes to the game's DOM or state.
(() => {
  if (window.__lb) { cancelAnimationFrame(window.__lb.raf); delete window.__lb; }
  const E = () => performance.timeOrigin + performance.now();
  const o = { log: [], ft: [], last: {}, raf: 0 };
  window.__lb = o;
  const NOISE = /^(roadItem|roadItemColor|button-content|base-border|mid-border-base|mid-fill|icon-wrapper|svg|path|speaker|cross|first-stripe|second-stripe|pulsing-highlight|top-corner-gradient|tooltips-container|onboarding-bubble-container|desktop-drawer-container|game-3D-canvas.*|BigEye|Small|Cockroach|sound-control|mute-toggle|slider|fill|handle)$/;
  const onScreen = (r) => r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  const clean = (s) => (s || '').replace(/[⁦-⁩ ]/g, '').replace(/\s+/g, ' ').trim();
  const txt = (sel) => { const e = document.querySelector(`[data-role=${sel}]`); return e ? clean(e.innerText) : null; };
  // Read-only handle on the 3D game object (React fiber of the canvas -> Overlay3DComponent.game).
  // Only getters are read: camera pose, the camera manager's named target, and which meshes are
  // enabled and visible where. Nothing is called that changes the scene.
  const game = (() => { try { const c = document.querySelector('canvas'); const fk = Object.keys(c).find(k => k.startsWith('__reactFiber')); let f = c[fk]; for (let i = 0; f && i < 6; i++, f = f.return) if (f.stateNode && f.stateNode.game) return f.stateNode.game; } catch {} return null; })();
  const r3 = (x, d = 3) => (Math.round(x * 10 ** d) / 10 ** d);
  const live = (m) => { try { return m.isEnabled() && m.isVisible && m.visibility > 0.01 && (!m.getTotalVertices || m.getTotalVertices() > 0); } catch { return false; } };
  const base = new Set();
  if (game) for (const m of game.scene.meshes) if (live(m)) base.add(m.uniqueId);
  o.base = base.size;
  let fn = 0;
  const opCache = new WeakMap();
  const sample = () => {
    fn++;
    const cur = {};
    cur.balance = txt('balance-label-value') ?? txt('balance-value');
    cur.total = txt('total-bet-label-value') ?? txt('total-bet-value');
    cur.deal = txt('spin-button-label');
    if (game) {
      const cam = game.scene.activeCamera; const t = cam.target;
      cur.cam = [r3(cam.alpha), r3(cam.beta), r3(cam.radius), r3(t.x), r3(t.y), r3(t.z), r3(cam.fov, 4)].join(',');
      cur.camTarget = String(game.cameraManager.currentTarget) + (game.cameraManager.flyingToTarget ? '>' + game.cameraManager.flyingToTarget : '');
      if (fn % 3 === 0) {
        const dyn = {};
        for (const m of game.scene.meshes) {
          if (base.has(m.uniqueId) && !/card|tomb|lightning|multip|text|tag|chip/i.test(m.name)) continue;
          if (!live(m)) continue;
          const p = m.getAbsolutePosition();
          const k = m.name.replace(/\s+/g, '_').slice(0, 40);
          dyn[k] = (dyn[k] ? dyn[k] + ';' : '') + [r3(p.x, 2), r3(p.y, 2), r3(p.z, 2)].join(',') + (m.visibility < 0.99 ? '@' + r3(m.visibility, 1) : '');
        }
        for (const k in dyn) cur['m:' + k] = dyn[k];
        for (const k in o.last) if (k.startsWith('m:') && !(k.slice(2) in dyn)) cur[k] = null;
      }
    }
    if (fn % 3 === 0) {
      const seen = new Set();
      for (const e of document.querySelectorAll('[data-role]')) {
        const role = e.dataset.role; if (NOISE.test(role) || seen.has(role)) continue;
        const r = e.getBoundingClientRect(); if (!onScreen(r)) continue;
        let op = 1; let n = e; let hidden = false;
        for (let i = 0; n && n.nodeType === 1 && i < 14; i++, n = n.parentElement) {
          const cs = getComputedStyle(n);
          if (cs.display === 'none' || cs.visibility === 'hidden') { hidden = true; break; }
          op *= +cs.opacity;
        }
        if (hidden || op < 0.05) continue;
        seen.add(role);
        const t = clean(e.innerText).slice(0, 48);
        cur['r:' + role] = (Math.round(op * 10) / 10).toFixed(1) + '|' + Math.round(r.top) + ',' + Math.round(r.left) + ',' + Math.round(r.width) + '|' + t;
      }
      for (const k in o.last) if (k.startsWith('r:') && !(k in cur)) cur[k] = null;
    }
    const t = E();
    for (const k in cur) if (cur[k] !== o.last[k]) { o.log.push([t, k, cur[k]]); o.last[k] = cur[k]; }
  };
  const loop = () => { o.ft.push(E()); try { sample(); } catch (err) { o.log.push([E(), 'error', String(err).slice(0, 120)]); } o.raf = requestAnimationFrame(loop); };
  o.raf = requestAnimationFrame(loop);
  o.drain = () => { const r = { log: o.log, ft: o.ft }; o.log = []; o.ft = []; return r; };
  o.state = () => ({ balance: o.last.balance, total: o.last.total, deal: o.last.deal, cam: o.last.cam, camTarget: o.last.camTarget, roles: Object.keys(o.last).filter(k => k.startsWith('r:') && o.last[k]).map(k => k.slice(2)) });
  o.stop = () => { cancelAnimationFrame(o.raf); delete window.__lb; };
  return 'installed';
})()

#!/usr/bin/env python3
"""bundle_facts.py BUNDLE_DIR OUT.json -- locate the Dream Catcher facts this campaign cites in the shipped bundles.

Each fact records the file name and SHA-256, the byte offset of the match and the matched text (at most 400 bytes
of minified code: parameters, never assets). A fact that is not found is recorded as not found, never guessed.
"""
import json, os, re, sys, hashlib
bd, out = sys.argv[1:3]
GAME, BRAND, COMMONS = 'rngmoneywh.horizon.a6d78ca3.js', 'rngdc.branding.standard.2978441f.js', 'commons.rng.c32885cc.js'
FACTS = [
  ('camera.platform_params', BRAND, rb'const bc=n\.S0\.ToRadians\(270\),dc=\{.{0,1100}?defaultAlpha:bc\}\};'),
  ('camera.animation_params', BRAND, rb'const wc=\{\[E\.\$J\.FocusOnWheel\].{0,1900}?\}\}\}\}\};'),
  ('camera.relax_sway_profile', BRAND, rb'const gc=\(c,l,x\)=>\{.{0,260}'),
  ('camera.relax_sway_ranges', BRAND, rb'T\._\(this,"alphaChanges",\[.{0,160}?\]\)'),
  ('camera.direct_focus_render', BRAND, rb'renderWithDirectFocus\(\)\{const c=G\.X\.Lerp.{0,330}'),
  ('camera.fov_fit', BRAND, rb'updateFOVCalculations\(\)\{.{0,1200}?distanceForHeight\(c\)\{.{0,120}'),
  ('camera.target_names', GAME, rb'm\.Wheel="Wheel",m\.Overview="Overview",m\.Multiply="Multiply",m\.Tease="Tease",m\.FlyCamera="FlyCamera"'),
  ('camera.fly_to_wheel_uses_random_sway_on_relax', BRAND, rb'flyToWheel\(c,l\)\{.{0,420}'),
  ('camera.tease_start', BRAND, rb'startTeaseAnimation\(\)\{.{0,360}'),
  ('wheel.physics_params', BRAND, rb'const k=\{direction:1,minSpins:1.{0,260}?maxBend:\.82\}'),
  ('wheel.step_and_tween_phases', BRAND, rb'v=1e3/240.{0,1400}?M=X\(4095,1\)'),
  ('wheel.snap_throttle', BRAND, rb'update\(c\)\{if\(c<1e-4&&\(c=0\).{0,200}'),
  ('wheel.spin_entry', BRAND, rb'const T=x===f\.hR\.Fast\?\.25\*Math\.random\(\):Math\.random\(\),C=x===f\.hR\.Slow\?2:1;.{0,420}'),
  ('wheel.tween_update', BRAND, rb'updateTweenSpin\(c\)\{.{0,420}'),
  ('wheel.start_tween', BRAND, rb'startTweenSpin\(\)\{let c;this\.wheelMode=3,this\.elapsed=0,this\.duration=P.{0,120}'),
  ('wheel.cancel_spin', BRAND, rb'cancelSpin\(c=900\)\{.{0,140}'),
  ('wheel.pump', BRAND, rb'pump\(\)\{1===this\.wheelMode.{0,140}'),
  ('ui.delays', GAME, rb'const iC=\{"Delays\.PauseAfterSpin":5e3.{0,200}?\}'),
  ('ui.game_result_show_delay', GAME, rb'get gameResultShowDelay\(\)\{.{0,100}'),
  ('ui.auto_spin_delay_config', GAME, rb'autoSpinDelay:Number\(m\.auto_spin_delay\)\|\|0'),
  ('ui.multiplier_autospin_timer', GAME, rb'getAdjustedMultiplierAutoSpinDelay\(\)\{const\{multiplierAutoSpinDelay:m\}.{0,200}'),
  ('ui.spin_handler', GAME, rb'async spin\(m=!1\)\{.{0,1700}?SpinPressed\}\)\}'),
  ('ui.forward_quick_spin', GAME, rb'forward\(\)\{const m=this\.rootStore\.ui\.stopMode.{0,420}'),
  ('ui.footer_collapse', GAME, rb'get isFooterCollapsed\(\)\{.{0,420}'),
  ('ui.bet_spot_size', GAME, rb'get betSpotSize\(\)\{.{0,460}'),
  ('ui.grid_layout_percents', GAME, rb'get bettingGridScaleLayoutPercents\(\)\{.{0,200}'),
  ('round.result_flow', GAME, rb'd\.gamePhase\.setPhase\(Gm\.Qc\.Spinning\),d\.round\.setSpins.{0,2400}?d\.round\.setIsFirstRound\(!1\)\}'),
  ('round.win_type', GAME, rb'H=\(t=N\.payout,r=B>1,.{0,200}'),
  ('round.payout_factor', GAME, rb'function hH\(m\)\{switch\(m\)\{.{0,320}'),
  ('round.show_result', GAME, rb'function vH\(m,d,N,B,z\)\{.{0,900}'),
  ('speed.enum', GAME, rb'm\.Normal="normal",m\.Fast="fast",m\.Slow="slow".{0,160}'),
  ('speed.first_round_fast_forward', GAME, rb'const bC=\[Am\.hR\.Slow,Am\.hR\.Normal,Am\.hR\.Fast\];.{0,300}'),
  ('sound.enum', GAME, rb'm\.SpinStart="SpinStart",m\.PlaySnap="PlaySnap".{0,900}?m\}\(\{\}\)'),
  ('scene.wheel_center_colors', BRAND, rb'wheelCenter:\{\[C\._\.Sector1\].{0,700}?\}\},textures'),
  ('scene.environment_levels', BRAND, rb'environment:\{studio:\{.{0,200}?\}\}'),
  ('scene.result_slice_emissive', BRAND, rb'setSliceEmissiveLevel\(c,l,x\)\{.{0,160}'),
  ('keys.shortcut_map', COMMONS, rb'const Y=\{undo:\[B\.xZ\(c\.DD\.Z,"ctrl"\).{0,700}?startRound:\[B\.xZ\(c\.DD\.Space\)\]'),
  ('keys.space_debounce', GAME, rb'this\.debouncedKeyDownHandler=H\.A\(this\.keyDownHandler,300,\{leading:!0,trailing:!1\}\)'),
  ('render.device_pixel_ratio', GAME, rb'function Xm\(m\)\{const d=window\.devicePixelRatio\|\|1;.{0,400}'),
]
res = {'bundle_dir_files': {}, 'facts': []}
cache = {}
for f in sorted(os.listdir(bd)):
    b = open(os.path.join(bd, f), 'rb').read(); cache[f] = b
    res['bundle_dir_files'][f] = {'bytes': len(b), 'sha256': hashlib.sha256(b).hexdigest()}
BIG = ('round.result_flow','camera.animation_params','ui.spin_handler','camera.platform_params','wheel.step_and_tween_phases','camera.fov_fit')
for name, f, pat in FACTS:
    m = re.search(pat, cache[f], re.S)
    if not m: res['facts'].append({'fact': name, 'file': f, 'found': False}); continue
    txt = m.group(0).decode('utf-8', 'replace')
    res['facts'].append({'fact': name, 'file': f, 'sha256': res['bundle_dir_files'][f]['sha256'], 'offset': m.start(), 'length': len(m.group(0)), 'text': txt[:2600] if name in BIG else txt[:400], 'truncated': len(txt) > (2600 if name in BIG else 400)})
json.dump(res, open(out, 'w'), indent=1)
for x in res['facts']: print(x['fact'], x.get('offset', 'NOT FOUND'), x.get('length', ''))

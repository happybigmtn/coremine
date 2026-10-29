#!/usr/bin/env python3
"""Locate the timing, camera, lightning and branding facts cited in the XXXtreme REA document.

python3 bundle_facts.py BUNDLE_DIR OUT.json
Each fact records the file, its SHA-256, the byte offset of the match and the matched text
(minified parameters only, never asset bytes). A fact that is not found is recorded as not found.
"""
import json, os, re, sys, hashlib
d, out = sys.argv[1:3]
GAME, BRAND = 'rngroulett.horizon.preview.b2b301e5.js', '719.00c84aad.js'
FACTS = [
  ('timing.module_26636', GAME, rb'26636\(B,I,b\)\{.*?"Ki",0,\{.*?\}\]\)\}'),
  ('timing.xxxtreme_lightning_timeline_fb', GAME, rb'const fb=\{yellowGatheringDuration.*?\},kb=\{[^}]*\}'),
  ('timing.xxxtreme_tombstone_and_phone_camera_delay', GAME, rb'function Zb\(B,I\)\{.*?I\.tombstoneDelayWhenNoDoubles\}'),
  ('timing.xxxtreme_timeline_sequence', GAME, rb'createTimeline\(\{name:"FirstPersonXXXTremeLightning"\}\).{0,200}'),
  ('timing.xxxtreme_spin_duration_from_timeline', GAME, rb'f=Ib\.y\(q\.getEvents\(\)\)/1e3\+kb\[t\];b\(XB\.lH\(f\)\),b\(XB\.fR\(f\)\)'),
  ('timing.lightning_classic_initial_spin', GAME, rb'minInitialSpinLightningDuration:E\.minInitialSpinDuration\}'),
  ('timing.winning_lightning_strike', GAME, rb'setTimeout\(\(\)=>\{AB\.Mv\(AB\.mO\.WinningLightning\),B\?\.\(\)\},1e3\*A\.Ki\.winningLightningStrikeDuration\)'),
  ('outcome.lucky_types', GAME, rb'B\.luckyNumbers\.map\(b=>\(\{number:b\.number,multiplier:b\.multiplier,type:B\.luckySplits\?\.\[b\.number\]\?"double":I\.includes\(b\.number\)\?"chain":"base"\}\)\)'),
  ('outcome.lightning_start_points_outside_bets', GAME, rb'const mb=\[lb\.Ph\.BET_CONFIGURATION_DOZEN.{0,220}\]'),
  ('camera.names', GAME, rb'B\.Intro="intro",B\.IntroMidPoint="introMidPoint".{0,420}?B\}\(\{\}\)'),
  ('camera.desktop.targets_radii_alphas_betas', GAME, rb'yE=\{\[R\.j\.Intro\].*?\},sE=16/9'),
  ('camera.desktop.wheel_override', GAME, rb'this\.cameraTargets=\{\.\.\.yE,\[R\.j\.Wheel\]:new _b\.Pq\(-\.2,1\.12,0\).{0,330}'),
  ('camera.lightning_controller_intro_override', GAME, rb'class _E extends NE\{.{0,200}?\}\}'),
  ('camera.controller_choice', GAME, rb'getCameraController\(\)\{return this\.props\.deviceSupport\.IS_PHONE\?wE:this\.props\.isLightningRoulette\|\|this\.props\.isXLRoulette\?_E:NE\}'),
  ('camera.adjusted_radius', GAME, rb'getAdjustedRadius\(B\)\{return B&&\(t.{0,200}'),
  ('camera.phone.radii_and_aspects', GAME, rb'PE=\{\[R\.j\.Intro\].*?OE=\{[^}]*\}'),
  ('camera.phone.orientation_alpha_and_wheel_targets', GAME, rb'function ME\(B\)\{.{0,200}'),
  ('scene.lightning_children', GAME, rb'if\(this\.props\.isLightningRoulette\|\|this\.props\.isXLRoulette\)\{.{0,520}'),
  ('scene.shadow_light', GAME, rb'const K=new QE\.Z\(Fc\.CO\.Shadow,new _b\.Pq\(\.6,-1,-\.6\),B\).{0,420}'),
  ('sound.xxxtreme_events', GAME, rb'XxxtremeLightningChainStrike[A-Za-z0-9]*="[^"]+"'),
  ('highlight.colours', GAME, rb'"activeColor",KK\.yH\("#ffec14"\)\),Y\._\(this,"dimedColor",KK\.yH\("#9a9032"\)\)'),
  ('colour.xxxtreme_chain_double_module_13819', GAME, rb'13819\(B,I,b\)\{.*?\]\)\}'),
  ('branding.lightning_bundle', BRAND, rb'backgroundMusic:\{src:L\.Ck\.LightningBetsOpenBackground.{0,1400}'),
]
res = []
for key, f, pat in FACTS:
    b = open(os.path.join(d, f), 'rb').read(); h = hashlib.sha256(b).hexdigest()
    ms = list(re.finditer(pat, b, re.S))
    if not ms: res.append({'fact': key, 'file': f, 'sha256': h, 'found': False}); continue
    m = ms[0]; txt = m.group(0).decode('utf8', 'replace')
    res.append({'fact': key, 'file': f, 'sha256': h, 'found': True, 'offset': m.start(), 'matches': len(ms), 'text': txt[:9000], 'truncated': len(txt) > 9000})
json.dump(res, open(out, 'w'), indent=1)
for r in res: print(r['fact'], r['found'], r.get('offset'), len(r.get('text', '')))

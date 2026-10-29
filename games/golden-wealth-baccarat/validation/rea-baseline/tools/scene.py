"""scene.py BODIES_DIR DISTRIBUTIONS_JSON > scene.json -- camera targets and moves, lights and the scene graph of the
reference, from the bundle's literal configuration (transcribed below with the bundle offsets where they were read)
and the shipped Babylon scene descriptors (parsed here: mesh names, material parameters, camera paths; no geometry,
texture or other asset data is copied). Observed camera durations come from distributions.json."""
import json, sys, os, glob, math
bodies, distp = sys.argv[1:3]; dist = json.load(open(distp))
def pose(p, t):
    d = [p[i] - t[i] for i in range(3)]; r = math.sqrt(sum(x * x for x in d))
    return {'position': p, 'target': t, 'radius': round(r, 3), 'elevation_deg': round(math.degrees(math.atan2(d[1], math.hypot(d[0], d[2]))), 1)}
def obs(dev, beat):
    x = dist.get(dev, {}).get(beat, {}).get('all'); return {k: x[k] for k in ('n', 'min', 'median', 'max')} if x else None
descriptors = {}
for f in sorted(glob.glob(os.path.join(bodies, '*.babylon'))):
    d = json.load(open(f)); name = os.path.basename(f).split('-', 1)[1]
    mats = [{k: m.get(k) for k in ('name', 'customType', 'diffuse', 'emissive', 'metallic', 'roughness', 'alpha', 'disableLighting') if k in m} for m in d.get('materials', [])]
    cams = [{'keys': len(a.get('keys', [])), 'fps': a.get('framePerSecond'), 'property': a.get('property')} for c in d.get('cameras', []) for a in c.get('animations', [])]
    descriptors[name] = {'meshes': [m.get('name') for m in d.get('meshes', []) if m.get('name')][:200], 'mesh_count': len(d.get('meshes', [])), 'materials': mats, 'camera_animations': cams}
out = {
 'source': 'bundle rngbaccara.goldenweal.59896b8f.js (Golden Wealth table config near char 163,800; desktop camera targets near 192,000; mobile target builder near 326,000) and the scene descriptors loaded with it',
 'camera': {
  'type': 'Babylon free camera; named targets interpolated with SineEase in-out (export kc: easeInCore = 1 - sin(pi/2 * (1 - t)))',
  'fov_rad': {'desktop': 0.5632, 'mobile': round(math.radians(45), 4)},
  'fov_note': 'desktop vertical 32.3 deg (54.4 deg horizontal at 16:9); mobile targets set 45 deg',
  'desktop_targets': {
   'RoomFocus_initial': {'target': [0, 0.72, 0.32], 'alpha_deg': 270, 'beta_deg': 72, 'radius': 5.871},
   'TableFocus_betting': pose([0, 1.68, -1.56], [0, 0.73, 0.1]),
   'TableDealing_deal': pose([0, 1.8326, -1.1637], [0, 0.65, 0.35]),
   'TableWin': 'same pose as TableDealing on desktop',
   'TableIdle': 'cameraidle.babylon path (361 keys at 30 fps), idle animation speed ratio 0.1, first frame held 15 s; entered after screenSaverTimeout 20000 ms'},
  'desktop_moves_configured_s': {'RoomFocus->TableFocus': 5, 'TableFocus->TableDealing': 2, 'TableDealing->TableWin': 0.8, 'TableDealing/TableWin->TableFocus': 1.5, 'TableIdle->TableFocus': 0.5},
  'mobile_targets': {
   'portrait': {'RoomFocus': {'beta_deg': 30}, 'TableIdle': {'beta_deg': 30}, 'TableFocus': {'beta_deg': 30, 'fov_deg': 45}, 'TableDealing': {'beta_deg': 15, 'target_offset': [0, 0, 0.2], 'radius_scale': 0.8}, 'TableWin': {'beta_deg': 15, 'target_offset': [0, 0, 0.2], 'radius_scale': 0.8}},
   'landscape': {'RoomFocus': {'beta_deg': 60}, 'TableIdle': {'beta_deg': 60}, 'TableFocus': {'beta_deg': 60}, 'TableDealing': {'beta_deg': 60, 'target_offset': [0, 0, 0.16], 'radius_scale': 0.9}, 'TableWin': {'beta_deg': 57, 'target_offset': [0, 0, 0.16], 'radius_scale': 0.9}},
   'alpha_deg': 270, 'room_radius': 5.4, 'table_size_options': {'portrait': {'borderSize': 0.13, 'horizontalScale': 0.65}, 'landscape': {'borderSize': 0.05, 'horizontalScale': 1.7, 'ratio_2.2': {'horizontalScale': 2.6, 'shiftCameraTargetY': 0.12}}}},
  'mobile_moves_configured_s': {'TableFocus->TableDealing': 1, 'TableDealing->TableWin': 0.8, 'TableDealing/TableWin->TableFocus': 1.5, 'RoomFocus->TableFocus': 5, 'TableIdle->TableFocus': 0.5},
  'observed_ms': {dev: {'to_deal': obs(dev, 'cam_to_deal_dur'), 'to_table': obs(dev, 'cam_to_table_dur')} for dev in dist}},
 'lights': {
  'Main': {'type': 'hemispheric', 'direction': [0, 1, -1.1], 'intensity': 1, 'ground_color': [0, 0, 0], 'shadows': False},
  'Shadow': {'type': 'spot', 'angle_deg': 36.2, 'intensity': 0, 'specular': [0, 0, 0], 'shadow_map': 1024, 'filter': 'PCF on WebGL2 (else blur exponential)', 'transparency_shadow': True, 'refresh_rate': 0}},
 'environment': {'texture': 'default.env', 'level': 1, 'rotation_deg': [0, 115, 0], 'clear_color': 'black'},
 'image_processing': 'not recovered for this scene (shared defaults exposure 0.8, contrast 1.2, tone mapping exist in commons but were not traced to this table)',
 'golden_rack': {'gap': 1.1, 'cards_on_full_length': 6, 'portrait_screen_x': '0.5 * width, y 0'},
 'shoe_mobile_portrait_z': 0.36,
 'table_material_preload': ['room', 'room_golive', 'multipliers', 'table'],
 'descriptors': descriptors}
json.dump(out, sys.stdout, indent=1)

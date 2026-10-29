"""Project the standard-table anchors through the reference camera poses (Babylon conventions:
left-handed, row vectors, ArcRotateCamera, vertical-fixed FOV, Euler = RotationYawPitchRoll(y,x,z))."""
import json, math, sys
MODEL = sys.argv[1]
d = json.load(open(MODEL))
nodes = {}
for kind in ['meshes', 'transformNodes']:
    for n in d.get(kind) or []:
        nodes[n['id']] = n
byname = {n['name']: n for n in nodes.values()}

def matmul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]
def quat_ypr(y, x, z):
    hr, hp, hy = z * .5, x * .5, y * .5
    sr, cr, sp, cp, sy, cy = math.sin(hr), math.cos(hr), math.sin(hp), math.cos(hp), math.sin(hy), math.cos(hy)
    return (cy * sp * cr + sy * cp * sr, sy * cp * cr - cy * sp * sr, cy * cp * sr - sy * sp * cr, cy * cp * cr + sy * sp * sr)
def compose(s, q, t):
    x, y, z, w = q
    xx, yy, zz, xy, zw, zx, yw, yz, xw = x*x, y*y, z*z, x*y, z*w, z*x, y*w, y*z, x*w
    r = [[1 - 2*(yy+zz), 2*(xy+zw), 2*(zx-yw)], [2*(xy-zw), 1 - 2*(zz+xx), 2*(yz+xw)], [2*(zx+yw), 2*(yz-xw), 1 - 2*(yy+xx)]]
    m = [[r[i][j] * s[i] for j in range(3)] + [0] for i in range(3)]
    m.append([t[0], t[1], t[2], 1])
    return m
def local(n):
    rq = n.get('rotationQuaternion')
    q = tuple(rq) if rq else quat_ypr(n.get('rotation', [0, 0, 0])[1], n.get('rotation', [0, 0, 0])[0], n.get('rotation', [0, 0, 0])[2])
    return compose(n.get('scaling', [1, 1, 1]), q, n.get('position', [0, 0, 0]))
def world(n):
    m = local(n)
    p = n.get('parentId')
    while p and p in nodes:
        m = matmul(m, local(nodes[p])); p = nodes[p].get('parentId')
    return m
def wpos(name):
    m = world(byname[name]); return [m[3][0], m[3][1], m[3][2]]
def xf(p, m):
    v = [p[0], p[1], p[2], 1]
    return [sum(v[k] * m[k][j] for k in range(4)) for j in range(4)]

tc = wpos('circle_center'); bc = wpos('dummy_betspot'); cc = wpos('dummy_chips'); gb = wpos('gamebutton_parent'); dealer = wpos('seat5')
r = bc[2] - tc[2]
def seat(l, n=5, step=math.pi / 6):
    a = step * (l - n // 2) + (0 if n % 2 else .5 * step)
    return a, [math.sin(a) * r + tc[0], bc[1], math.cos(a) * r + tc[2]]
def rot_y(p, a):
    return [p[0] * math.cos(a) + p[2] * math.sin(a), p[1], -p[0] * math.sin(a) + p[2] * math.cos(a)]
seat0 = byname['seat0']
pp_local = byname['seat0_pp_trigger']['position']; t213_local = byname['seat0_213_trigger']['position']
anchors = {'table_center': tc, 'bet_spot_center': bc, 'chip_selector_center': cc, 'game_buttons_center': gb, 'dealer_cards_seat5': dealer}
for l in range(5):
    a, p = seat(l)
    anchors[f'seat{l}_main'] = p
    for nm, lp in (('pp', pp_local), ('213', t213_local)):
        q = rot_y(lp, a); anchors[f'seat{l}_{nm}'] = [p[0] + q[0], p[1] + q[1], p[2] + q[2]]
for k in sorted(byname):
    if k.startswith('gamebutton_dummy') or k.startswith('chiprack'):
        anchors[k] = wpos(k)

def view_proj(cam, W, H):
    al, be, ra, fov = cam['alpha'], cam['beta'], cam['radius'], cam['fov']
    t = cam['target']
    eye = [t[0] + ra * math.cos(al) * math.sin(be), t[1] + ra * math.cos(be), t[2] + ra * math.sin(al) * math.sin(be)]
    zx = [t[i] - eye[i] for i in range(3)]; nz = math.sqrt(sum(c * c for c in zx)); zx = [c / nz for c in zx]
    up = [0, 1, 0]
    xa = [up[1]*zx[2]-up[2]*zx[1], up[2]*zx[0]-up[0]*zx[2], up[0]*zx[1]-up[1]*zx[0]]; nx = math.sqrt(sum(c*c for c in xa)); xa = [c/nx for c in xa]
    ya = [zx[1]*xa[2]-zx[2]*xa[1], zx[2]*xa[0]-zx[0]*xa[2], zx[0]*xa[1]-zx[1]*xa[0]]
    def proj(p):
        v = [p[i] - eye[i] for i in range(3)]
        cx, cy, cz = sum(v[i]*xa[i] for i in range(3)), sum(v[i]*ya[i] for i in range(3)), sum(v[i]*zx[i] for i in range(3))
        f = 1 / math.tan(fov / 2); asp = W / H
        nxp, nyp = cx * f / asp / cz, cy * f / cz
        return [round((nxp + 1) / 2 * W, 1), round((1 - nyp) / 2 * H, 1), round(cz, 3)]
    return eye, proj

R = math.radians
cams = {
  'betting_dealing_insurance_payout': dict(alpha=R(270), beta=R(43), radius=3.21, fov=R(22.3), target=[0, .5, .24]),
  'dealer': dict(alpha=R(270), beta=R(30), radius=2.5, fov=R(22.3), target=[0, .4, .24]),
  'intro_start': dict(alpha=R(270), beta=R(77), radius=9.3, fov=R(22.3), target=[0, .94, .24]),
}
for l in range(5):
    a, p = seat(l)
    cams[f'seat{l}'] = dict(alpha=R(270) - a, beta=R(49.5), radius=2.4, fov=R(22.5), target=[tc[0], .465, tc[2]])
out = {'model': MODEL.split('/')[-1], 'world_m': {k: [round(c, 4) for c in v] for k, v in anchors.items()}, 'views': {}}
for W, H in ((1440, 810), (1024, 576), (1440, 900)):
    for cn, cam in cams.items():
        eye, proj = view_proj(cam, W, H)
        out['views'].setdefault(f'{W}x{H}', {})[cn] = {'eye_m': [round(c, 3) for c in eye], 'px': {k: proj(v)[:2] for k, v in anchors.items()}}
json.dump(out, open(sys.argv[2], 'w'), indent=1)
v = out['views']
for res in ('1440x900', '1440x810', '1024x576'):
    b = v[res]['betting_dealing_insurance_payout']['px']
    print(res, {k: b[k] for k in b if k.endswith('_main') or k in ('dealer_cards_seat5', 'chip_selector_center', 'game_buttons_center', 'table_center')})

# ---- felt share, spot and control sizes (appended) ----
def hull(pts):
    pts = sorted(set((round(p[0], 1), round(p[1], 1)) for p in pts))
    if len(pts) < 3: return pts
    def cr(o, a, b): return (a[0]-o[0])*(b[1]-o[1]) - (a[1]-o[1])*(b[0]-o[0])
    lo, up = [], []
    for p in pts:
        while len(lo) >= 2 and cr(lo[-2], lo[-1], p) <= 0: lo.pop()
        lo.append(p)
    for p in reversed(pts):
        while len(up) >= 2 and cr(up[-2], up[-1], p) <= 0: up.pop()
        up.append(p)
    return lo[:-1] + up[:-1]
def clip_area(poly, W, H):
    # Sutherland-Hodgman clip to the frame, then shoelace
    def clip(poly, inside, inter):
        out = []
        for i in range(len(poly)):
            a, b = poly[i - 1], poly[i]
            if inside(b):
                if not inside(a): out.append(inter(a, b))
                out.append(b)
            elif inside(a): out.append(inter(a, b))
        return out
    def ix(x0):
        return lambda a, b: (x0, a[1] + (b[1]-a[1]) * (x0-a[0]) / (b[0]-a[0]))
    def iy(y0):
        return lambda a, b: (a[0] + (b[0]-a[0]) * (y0-a[1]) / (b[1]-a[1]), y0)
    for ins, it in ((lambda p: p[0] >= 0, ix(0)), (lambda p: p[0] <= W, ix(W)), (lambda p: p[1] >= 0, iy(0)), (lambda p: p[1] <= H, iy(H))):
        poly = clip(poly, ins, it)
        if not poly: return 0
    return abs(sum(poly[i-1][0]*poly[i][1] - poly[i][0]*poly[i-1][1] for i in range(len(poly)))) / 2
cloth = byname['cloth']; cw = world(cloth); P = cloth['positions']
cloth_world = [xf((P[i], P[i+1], P[i+2]), cw)[:3] for i in range(0, len(P), 3)]
rim = byname['rimout']; rw = world(rim); P = rim['positions']
rim_world = [xf((P[i], P[i+1], P[i+2]), rw)[:3] for i in range(0, len(P), 3)]
def disc(center, radius, n=24):
    return [[center[0] + radius * math.cos(2*math.pi*k/n), center[1], center[2] + radius * math.sin(2*math.pi*k/n)] for k in range(n)]
sizes = {}
for W, H in ((1440, 810), (1024, 576)):
    for cn in ('betting_dealing_insurance_payout', 'dealer', 'seat2', 'seat0'):
        eye, proj = view_proj(cams[cn], W, H)
        rec = {}
        for nm, pts in (('felt', cloth_world), ('table_rim', rim_world)):
            pp = [proj(p) for p in pts if True]
            pp = [p for p in pp if p[2] > 0]
            hl = hull([(p[0], p[1]) for p in pp])
            xs = [p[0] for p in hl]; ys = [p[1] for p in hl]
            rec[nm + '_hull_px'] = [[round(a), round(b)] for a, b in hl]
            rec[nm] = {'bbox_px': [round(min(xs)), round(min(ys)), round(max(xs)), round(max(ys))], 'share_of_frame': round(clip_area(hl, W, H) / (W * H), 3)}
        def extent(center, radius):
            pp = [proj(p) for p in disc(center, radius)]
            return [round(max(p[0] for p in pp) - min(p[0] for p in pp), 1), round(max(p[1] for p in pp) - min(p[1] for p in pp), 1)]
        rec['main_spot_px_wh'] = extent(anchors['seat2_main'], 0.048)
        rec['side_spot_px_wh'] = extent(anchors['seat2_pp'], 0.028)
        rec['chip_px_wh_scale1'] = extent(anchors['chip_selector_center'], 0.0199)
        rec['decision_button_frame_px_wh_scale1'] = extent(anchors['game_buttons_center'], 0.0644)
        sizes.setdefault(f'{W}x{H}', {})[cn] = rec
out['sizes'] = sizes
json.dump(out, open(sys.argv[2], 'w'), indent=1)
print(json.dumps(sizes['1440x810'], indent=0)[:1500])

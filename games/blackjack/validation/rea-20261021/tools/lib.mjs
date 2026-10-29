// The capture session's browser-free parts (BJ-19 C1, C2, C5): the device profiles, the click
// map each profile needs, the audio sink, how a round ends and the run's exit status. session.mjs
// imports them; check.mjs tests them offline.
export const PROFILES = {
  desktop: { w: 1440, h: 900, dpr: 1, mobile: false },
  small: { w: 1024, h: 768, dpr: 1, mobile: false },
  wide: { w: 1440, h: 810, dpr: 1, mobile: false },
  wide_small: { w: 1024, h: 576, dpr: 1, mobile: false },
  portrait: { w: 390, h: 844, dpr: 3, mobile: true },
  landscape: { w: 844, h: 390, dpr: 3, mobile: true },
};

/** The click-map fields every runnable profile needs. */
export const LAYOUT_FIELDS = ['sc', 'chip', 'seats', 'pp', 't213'];

const point = (v) => Array.isArray(v) && v.length === 2 && v.every(Number.isFinite);
const valid = {
  sc: point,
  chip: point,
  seats: (v) => Array.isArray(v) && v.length === 5 && v.every(point),
  pp: point,
  t213: point,
};

/** A profile's click map from `layout` (tools/layout.json): `{ ok, map }`, or `{ ok: false,
 * unsupported }` when the file marks it unsupported, or `{ ok: false, missing }` naming the absent
 * or malformed fields. */
export function layoutFor(name, layout) {
  if (!Object.hasOwn(PROFILES, name)) return { ok: false, missing: ['profile'], error: `unknown profile "${name}"` };
  const map = layout[name];
  if (map && typeof map.unsupported === 'string') return { ok: false, unsupported: map.unsupported, error: `profile "${name}" is unsupported: ${map.unsupported}` };
  const missing = LAYOUT_FIELDS.filter((f) => !map || !valid[f](map[f]));
  if (missing.length) return { ok: false, missing, error: `profile "${name}" has no click map for: ${missing.join(', ')}` };
  return { ok: true, map };
}

/** The PulseAudio sink Chromium plays into and ffmpeg records the monitor of: one variable for
 * both (start-chrome.sh exports it as PULSE_SINK). */
export const sinkName = (env = process.env) => env.BJ_REA_SINK || 'bj_rea_sink';
export const audioSource = (env = process.env) => `${sinkName(env)}.monitor`;

/** Waits for betting to reopen; a timeout is the round's failure, never a success. */
export async function bettingAgain(waitFor, betting, ms = 60000) {
  const end = await waitFor(betting, ms);
  if (!end) throw new Error('betting did not reopen');
  return end;
}

/** The run's exit status: non-zero when any round failed. */
export const exitStatus = (rounds) => (rounds.some((r) => r.error) ? 1 : 0);

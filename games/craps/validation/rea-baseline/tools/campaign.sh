#!/bin/bash
# campaign.sh PORT PROFILE DEVICE CHUNKS ROLLS_PER_CHUNK TAG
# Fresh public-demo launch before every chunk (demo sessions expire), then timed rolls with the
# read-only observer, screencast and (AUDIO_SINK) the instance's own null-sink audio.
#
# Output is private (launch.mjs keeps the session-bearing entry URL and, with --net, response bodies):
# it goes to OUT_ROOT/TAG-cK, by default <repo>/research/evidence/games-craps-rea/raw (gitignored).
# An OUT_ROOT inside the repository that git does not ignore is refused (exit 2) before anything is written.
# Exit status: 0 when every chunk launched and captured, 1 when any launch or capture failed.
# Test hooks: NODE (interpreter), CAMPAIGN_SETTLE (seconds after launch), CAMPAIGN_DRY_RUN=1 (print the
# chunk directories and stop).
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
tools=$here/tools
repo=$(git -C "$here" rev-parse --show-toplevel)
PORT=$1; PROF=$2; DEV=$3; CH=$4; N=$5; TAG=$6
NODE=${NODE:-node}
SETTLE=${CAMPAIGN_SETTLE:-3}
root=${OUT_ROOT:-$repo/research/evidence/games-craps-rea/raw}
case "$root" in /*) ;; *) root=$PWD/$root ;; esac

private_or_refuse() {  # $1: an output directory (absolute)
  case "$1/" in
    "$repo"/*)
      if ! git -C "$repo" check-ignore -q "$1/session.json"; then
        echo "campaign.sh: refusing $1: inside the repository and not gitignored (captures are private)" >&2
        exit 2
      fi ;;
  esac
}

status=0
for k in $(seq 1 "$CH"); do
  out=$root/$TAG-c$k
  private_or_refuse "$out"
  if [ -n "${CAMPAIGN_DRY_RUN:-}" ]; then echo "$out"; continue; fi
  mkdir -p "$out"
  LP=
  if [ -n "${HOLD:-}" ]; then
    HOLD=1 CDP_PORT=$PORT "$NODE" "$tools/launch.mjs" "$out" "$PROF" > "$out/launch.log" 2>&1 &
    LP=$!
    held=
    for i in $(seq 1 150); do
      if grep -q '^held' "$out/launch.log"; then held=1; break; fi
      kill -0 "$LP" 2>/dev/null || break
      sleep 2
    done
    if [ -z "$held" ]; then echo "chunk $k: launch did not hold (see $out/launch.log)" >&2; status=1; kill "$LP" 2>/dev/null; wait "$LP" 2>/dev/null; continue; fi
  else
    if ! CDP_PORT=$PORT timeout 300 "$NODE" "$tools/launch.mjs" "$out" "$PROF" > "$out/launch.log" 2>&1; then
      echo "chunk $k: launch failed (see $out/launch.log)" >&2; status=1; continue
    fi
  fi
  sleep "$SETTLE"
  if ! MUTE_MUSIC=${MUTE_MUSIC:-} AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 "$NODE" "$tools/rounds.mjs" "$out" "$DEV" "$N" > "$out/rounds.log" 2>&1; then
    echo "chunk $k: capture failed (see $out/rounds.log)" >&2; status=1
  fi
  tail -1 "$out/rounds.log"
  if [ -n "$LP" ]; then kill "$LP" 2>/dev/null; wait "$LP" 2>/dev/null; fi
done
exit $status

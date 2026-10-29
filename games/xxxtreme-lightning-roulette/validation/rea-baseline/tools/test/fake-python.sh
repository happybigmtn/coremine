#!/bin/bash
# Stand-in analysis interpreter for run-all.test.sh: no NumPy needed. FAIL_SESSION makes analyse.py fail
# on that session, GOOD_BANDS makes aggregate.py emit the frozen (passing) bands; anything else falls through to the system python3 (check_cadence.py is stdlib only).
case "$1" in
  -c) exit 0 ;;
  tools/features.py) touch "$2/features.npz" ;;
  tools/analyse.py) [ "$3" = "raw/${FAIL_SESSION:-none}" ] && exit 1; echo '{"stub": 1}' ;;
  tools/aggregate.py) if [ -n "${GOOD_BANDS:-}" ]; then cp cadence-bands.json "$3"; else echo '{"profiles": {}}' > "$3"; fi; echo '{}' > "$4" ;;
  *) exec python3 -I "$@" ;;
esac

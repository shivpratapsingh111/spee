#!/bin/bash
# Runs all desktop tests side by side, each in its own hidden session. Needs a release build.
cd "$(dirname "$0")"
docker build -q -t spee-pulse . >/dev/null || exit 1
run() { SPEE_RUN=$1 timeout 150 python3 "${@:2}" 2>/dev/null | grep -E '^(ok|FAIL|memory)' | sed "s/^/$1: /"; return "${PIPESTATUS[0]}"; }
pids=()
run loop loop.py & pids+=($!)
run apps apps.py & pids+=($!)
run live live.py & pids+=($!)
run paste failures.py paste & pids+=($!)
run window failures.py window & pids+=($!)
run mic failures.py mic & pids+=($!)
bad=0
for p in "${pids[@]}"; do wait "$p" || bad=1; done
[ $bad = 0 ] && echo "all passed" || echo "SOME FAILED"
exit $bad

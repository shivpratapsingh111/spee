#!/bin/bash
# run.sh sway.sh sway.py : runs one test in its own container with a hidden window manager. Needs a release build.
cd "$(dirname "$0")"; R=$(cd ../..; pwd); O=$R/tests/run/wm-$(basename "${2%.py}")$3
docker image inspect spee-wm >/dev/null 2>&1 || docker build -q -t spee-wm . || exit 1
rm -rf "$O"; mkdir -p "$O"
exec timeout ${LONGEST:-150} docker run --rm $LIMIT -e SPEE_PACE -e SWAY_EXTRA -e PYTHONPATH=/pace:/t -e PYTHONDONTWRITEBYTECODE=1 -v "$R/tests/pace:/pace:ro" --init --shm-size 1g \
  -v "$PWD:/t:ro" -v "$R:/s:ro" -v "$R/tests/fixtures:/f:ro" -v "$O:/out" spee-wm bash "/t/$1" "/t/$2" $3

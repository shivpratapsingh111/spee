#!/bin/bash
# run.sh wayland.py : runs one test in its own container with a hidden KDE session. Needs a release build.
cd "$(dirname "$0")"; R=$(cd ../..; pwd); O=$R/tests/run/kde-${1%.py}$2
docker image inspect spee-kde >/dev/null 2>&1 || docker build -t spee-kde . || exit 1
rm -rf "$O"; mkdir -p "$O"
exec timeout ${LONGEST:-120} docker run --rm $LIMIT -e WM -e SPEE_PACE -e PYTHONPATH=/pace -v "$R/tests/pace:/pace:ro" --init --shm-size 1g --device /dev/dri/renderD128 --group-add "$(stat -c %g /dev/dri/renderD128)" \
  -v "$PWD:/t:ro" -v "$R:/s:ro" -v "$R/tests/fixtures:/f:ro" -v "$O:/out" spee-kde bash "/t/${SESSION:-session.sh}" "/t/$1" $2

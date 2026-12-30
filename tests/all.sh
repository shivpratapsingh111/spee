#!/bin/bash
# Every desktop test, several at a time, each in its own hidden session. Needs: tools/cargo.sh build --release
cd "$(dirname "$0")"; O=run/results; mkdir -p $O; rm -f $O/*
gnome() { SPEE_RUN=$1 timeout 150 python3 gnome/"${@:2}" > "$O/gnome-$1" 2>/dev/null || echo "FAIL gnome-$1 ended badly" >> "$O/gnome-$1"; }
kde() { [ "$1" = slow ] && export LIMIT="-m 2g --memory-swap 2g --cpus 2 -e TINYASR_X86=sse2"; SESSION=${2:-session.sh} kde/run.sh "$1.py" > "$O/kde-$1" 2>/dev/null || echo "FAIL kde-$1 ended badly" >> "$O/kde-$1"; }
docker build -q -t spee-pulse gnome > /dev/null || exit 1
[ -d run/update ] || install/build-update.sh > /dev/null 2>&1
export O; export -f gnome kde
printf '%s\n' "gnome loop loop.py" "gnome apps apps.py" "gnome live live.py" "kde hard" "kde wayland" "gnome paste failures.py paste" "gnome old old.py" "gnome leaving leaving.py" "gnome window failures.py window" "gnome mic failures.py mic" "kde taken" "kde mixed" "kde portal" "kde slow x11.sh" "kde screen x11.sh" "kde plain x11.sh" "kde update x11.sh" "kde plain-ibus x11.sh" |
  xargs -P "${JOBS:-6}" -I{} bash -c '{}'
grep -hE '^(ok|FAIL|memory)' $O/* | cut -c1-110 | sort | uniq -c | sort -k2
! grep -q FAIL $O/* && echo "all passed"

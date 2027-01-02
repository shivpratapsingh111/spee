#!/bin/bash
# Every desktop test, several at a time, each in its own hidden session. Needs: tools/cargo.sh build --release
cd "$(dirname "$0")"; O=run/results; mkdir -p $O; rm -f $O/*
gnome() { SPEE_RUN=$1 timeout ${LONGEST:-150} python3 gnome/"${@:2}" > "$O/gnome-$1" 2>/dev/null || echo "FAIL gnome-$1 ended badly" >> "$O/gnome-$1"; }
kde() { [ "$1" = slow ] && export LIMIT="-m 2g --memory-swap 2g --cpus 2 -e TINYASR_X86=sse2"; SESSION=${2:-session.sh} kde/run.sh "$1.py" $3 > "$O/kde-$1$3" 2>/dev/null || echo "FAIL kde-$1$3 ended badly" >> "$O/kde-$1$3"; }
docker build -q -t spee-pulse gnome > /dev/null || exit 1
docker image inspect spee-wm > /dev/null 2>&1 || docker build -q -t spee-wm wm > /dev/null || exit 1
[ -d run/update ] || install/build-update.sh > /dev/null 2>&1
export PYTHONPATH="$PWD/pace" PYTHONDONTWRITEBYTECODE=1
export SPEE_PACE=$(python3 -c 'import os; print(os.environ["SPEE_PACE"])'); [ "$SPEE_PACE" = 1.0 ] || { echo "this computer is slow: waits are $SPEE_PACE times as long"; export LONGEST=450; }
i3() { WM=true kde i3 x11.sh; }
wm() { LONGEST=$((${LONGEST:-150} * 3)) wm/run.sh "$1.sh" "$2.py" > "$O/wm-$2" 2>/dev/null || echo "FAIL wm-$2 ended badly" >> "$O/wm-$2"; }
export O; export -f gnome kde i3 wm
printf '%s\n' "gnome loop loop.py" "gnome apps apps.py" "gnome live live.py" "gnome blind blind.py" "kde hard" "kde wayland" "gnome paste failures.py paste" "gnome old old.py" "gnome leaving leaving.py" "gnome window failures.py window" "gnome mic failures.py mic" "gnome settings settings.py look" "gnome mouse settings.py mouse" "gnome cross settings.py cross" "gnome set-keys settings.py keys" "gnome set-start settings.py start" "kde keys" "i3" "wm sway sway" "wm labwc byhand" "kde taken" "kde mixed" "kde portal session.sh front" "kde portal session.sh activated" "kde portal session.sh loginact" "kde slow x11.sh" "kde screen x11.sh" "kde plain x11.sh" "LONGEST=300 kde update x11.sh" "kde plain-ibus x11.sh" "kde window x11.sh plain" "kde window session.sh" |
  xargs -P "${JOBS:-6}" -I{} bash -c '{}'
# One at a time: most computers allow 128 file watchers, and without a free one Sublime Text does not notice the add-on.
for p in button basic edits moves frozen; do gnome sublime-$p sublime.py $p; done
# Needs tests/fetch-languages.py, once.
[ -d run/languages ] && { gnome set-languages settings.py languages & gnome set-scripts settings.py scripts & wait; }
grep -hE '^(ok|FAIL|memory)' $O/* | cut -c1-110 | sort | uniq -c | sort -k2
! grep -q FAIL $O/* && echo "all passed"

#!/bin/bash
# Inside the container: a hidden labwc session, a compositor that gives programs no keys, then the test given as arguments.
sleep() { command sleep "$(awk "BEGIN { print $1 * ${SPEE_PACE:-1} }")"; }; export -f sleep
export XDG_RUNTIME_DIR=/tmp/rt LANG=C.UTF-8 XDG_CURRENT_DESKTOP=labwc:wlroots XDG_SESSION_TYPE=wayland NO_AT_BRIDGE=1 PULSE_SERVER=unix:/tmp/pulse.sock \
  WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
mkdir -m 700 $XDG_RUNTIME_DIR
pulseaudio -n --daemonize=yes --exit-idle-time=-1 --disable-shm=1 -L 'module-native-protocol-unix auth-anonymous=1 socket=/tmp/pulse.sock' -L 'module-null-sink sink_name=voice rate=48000' 2>/dev/null
pactl set-default-source voice.monitor
parec -d voice.monitor --latency-msec=20 > /dev/null &
dbus-run-session -- labwc -s "bash -c 'python3 $* > /out/test.log 2>&1; pkill labwc'" > /out/labwc.log 2>&1
cat /out/test.log
grep -q FAIL /out/test.log && exit 1; exit 0

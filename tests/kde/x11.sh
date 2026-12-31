#!/bin/bash
# Inside the container: a hidden plain X11 desktop, then the test given as arguments. WM is the window manager, if not Xfce's.
sleep() { command sleep "$(awk "BEGIN { print $1 * ${SPEE_PACE:-1} }")"; }; export -f sleep
export XDG_RUNTIME_DIR=/tmp/rt LANG=C.UTF-8 XDG_CURRENT_DESKTOP=XFCE XDG_SESSION_TYPE=x11 NO_AT_BRIDGE=1 DISPLAY=:7 PULSE_SERVER=unix:/tmp/pulse.sock
unset WAYLAND_DISPLAY
mkdir -m 700 $XDG_RUNTIME_DIR
Xvfb :7 -screen 0 1280x800x24 > /out/xvfb.log 2>&1 &
pulseaudio -n --daemonize=yes --exit-idle-time=-1 --disable-shm=1 -L 'module-native-protocol-unix auth-anonymous=1 socket=/tmp/pulse.sock' -L 'module-null-sink sink_name=voice rate=48000' 2>/dev/null
pactl set-default-source voice.monitor
parec -d voice.monitor --latency-msec=20 > /dev/null &
sleep 1
exec dbus-run-session -- bash -c '${WM:-xfwm4} > /out/wm.log 2>&1 & sleep 1; exec python3 "$@"' -- "$@"

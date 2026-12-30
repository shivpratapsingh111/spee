#!/bin/bash
# Inside the container: a hidden KDE session, then the test given as arguments.
sleep() { command sleep "$(awk "BEGIN { print $1 * ${SPEE_PACE:-1} }")"; }; export -f sleep
export XDG_RUNTIME_DIR=/tmp/rt LANG=C.UTF-8 XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 XDG_SESSION_TYPE=wayland \
  QT_QUICK_BACKEND=software KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 NO_AT_BRIDGE=1 \
  WAYLAND_DISPLAY=wl-kde PULSE_SERVER=unix:/tmp/pulse.sock
mkdir -m 700 $XDG_RUNTIME_DIR
P=/usr/share/plasma-wayland-protocols/fake-input.xml
wayland-scanner client-header $P /tmp/fake.h && wayland-scanner private-code $P /tmp/fake-p.c && gcc -I/tmp -o /tmp/fake /t/fake.c /tmp/fake-p.c -lwayland-client || exit 1
pulseaudio -n --daemonize=yes --exit-idle-time=-1 --disable-shm=1 -L 'module-native-protocol-unix auth-anonymous=1 socket=/tmp/pulse.sock' -L 'module-null-sink sink_name=voice rate=48000' 2>/dev/null
pactl set-default-source voice.monitor
parec -d voice.monitor --latency-msec=20 > /dev/null &
exec dbus-run-session -- bash -c 'env -u WAYLAND_DISPLAY kwin_wayland --virtual --width 1280 --height 800 --xwayland --socket wl-kde > /out/kwin.log 2>&1 &
for i in $(seq 50); do [ -S /tmp/rt/wl-kde ] && break; sleep 0.1; done; sleep 1
export DISPLAY=:$(ls /tmp/.X11-unix | sed s/X// | head -1) XAUTHORITY=$(ls /tmp/rt/xauth_* 2>/dev/null | head -1)
dbus-update-activation-environment --all 2>/dev/null
$(ls /usr/lib/*/libexec/xdg-desktop-portal-kde) > /out/portal-kde.log 2>&1 & sleep 1.2
/usr/libexec/xdg-desktop-portal -r > /out/portal.log 2>&1 & sleep 0.8
exec python3 "$@"' -- "$@"

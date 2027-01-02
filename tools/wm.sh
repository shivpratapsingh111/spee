#!/bin/sh
# Opens i3, Sway or labwc in a window on this desktop, with the Spee built here running in it, to try Spee by hand.
#   tools/wm.sh i3 | sway | labwc          needs: tools/cargo.sh build --release
# Nothing is installed on this computer: the window manager runs in a container and draws into this desktop. The
# microphone is this computer's. Inside, `spee` is the command, and Super+Return (i3, Sway) opens a terminal.
# This desktop keeps Super+Z for itself if Spee runs here too: click into the window first, or quit Spee outside.
set -eu
cd "$(dirname "$0")/.."
wm=${1:-i3}
docker image inspect spee-wm > /dev/null 2>&1 || docker build -t spee-wm tests/wm
run=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
common="--rm -it --init --shm-size 1g -u $(id -u):$(id -g) -v $PWD:/s:ro -v $run/pulse/native:/tmp/pulse.sock -e PULSE_SERVER=unix:/tmp/pulse.sock
  -e HOME=/tmp/home -e XDG_RUNTIME_DIR=/tmp/rt -e LANG=C.UTF-8 -e SPEE_DEBUG=1 -e SPEE_MODELS=/s/models -e WM=$wm"
inside='
mkdir -p -m 700 /tmp/rt /tmp/home/.local/bin /tmp/home/.local/share/applications /tmp/home/.config/i3 /tmp/home/.config/sway
ln -sf /s/target/release/spee /tmp/home/.local/bin/spee; export PATH=/tmp/home/.local/bin:$PATH
printf "[Desktop Entry]\nType=Application\nName=Spee\nExec=/s/target/release/spee\nIcon=org.spee.Spee\n" > /tmp/home/.local/share/applications/org.spee.Spee.desktop
sed "s/^set \$mod Mod1/set \$mod Mod4/; s/^exec i3-config-wizard//" /etc/i3/config > /tmp/home/.config/i3/config
{ echo "exec xterm"; echo "exec spee"; } >> /tmp/home/.config/i3/config
{ sed "s/^set \$term .*/set \$term foot/; s/^output \* bg.*//" /etc/sway/config; echo "exec foot"; echo "exec spee"; } > /tmp/home/.config/sway/config
case $WM in
  i3) exec dbus-run-session -- i3 ;;
  sway) exec dbus-run-session -- sway ;;
  labwc) exec dbus-run-session -- labwc -s "sh -c \"foot & spee\"" ;;
esac'
case $wm in
  i3)
    command -v Xephyr > /dev/null || { echo "i3 needs Xephyr on this computer (Debian: sudo apt install xserver-xephyr)."; exit 1; }
    n=17; while [ -e /tmp/.X11-unix/X$n ]; do n=$((n + 1)); done
    Xephyr :$n -screen 1280x800 -title "i3 with Spee (Ctrl+Shift grabs the keyboard)" -no-host-grab 2> /dev/null &
    trap 'kill $!' EXIT
    sleep 1
    # shellcheck disable=SC2086
    docker run $common -v /tmp/.X11-unix:/tmp/.X11-unix -e DISPLAY=:$n -e XDG_SESSION_TYPE=x11 -e XDG_CURRENT_DESKTOP=i3 spee-wm sh -c "$inside"
    ;;
  sway | labwc)
    [ -n "${WAYLAND_DISPLAY:-}" ] || { echo "$wm needs a Wayland desktop to draw into."; exit 1; }
    # shellcheck disable=SC2086
    docker run $common -v "$run/$WAYLAND_DISPLAY:/tmp/rt-host/wayland-0" -e WAYLAND_DISPLAY=/tmp/rt-host/wayland-0 -e WLR_BACKENDS=wayland -e WLR_RENDERER=pixman \
      -e XDG_SESSION_TYPE=wayland -e XDG_CURRENT_DESKTOP=$wm spee-wm sh -c "$inside"
    ;;
  *) echo "tools/wm.sh i3 | sway | labwc"; exit 1 ;;
esac

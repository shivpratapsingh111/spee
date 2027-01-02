# i3, Sway and labwc with what their users usually have next to them, for tests and for trying Spee by hand (tools/wm.sh).
FROM debian:trixie
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
  i3-wm i3status suckless-tools sway swaybg labwc xwayland foot xterm mousepad gedit wtype grim wl-clipboard xclip \
  xvfb xdotool x11-utils x11-xserver-utils imagemagick ibus ibus-gtk3 ibus-gtk4 xdg-desktop-portal xdg-desktop-portal-gtk xdg-desktop-portal-wlr \
  pulseaudio pulseaudio-utils procps psmisc dbus-x11 dbus-user-session python3 curl ca-certificates libfontconfig1 \
  fonts-noto-core fonts-dejavu-core && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 1000 u && mkdir -m 1777 -p /tmp/.X11-unix
USER u

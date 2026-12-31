# KDE's window manager and an X11 desktop, both without a screen, for tests.
FROM debian:trixie
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
  kwin-wayland plasma-workspace kglobalacceld xdg-desktop-portal xdg-desktop-portal-kde xwayland \
  konsole kate firefox-esr chromium gnome-text-editor xterm mousepad \
  xvfb xfwm4 openbox xdotool x11-utils imagemagick ibus ibus-gtk3 ibus-gtk4 \
  pulseaudio pulseaudio-utils procps psmisc dbus-x11 dbus-user-session libkf6config-bin breeze-icon-theme \
  python3-gi gir1.2-gtk-3.0 gcc libc6-dev libwayland-dev wayland-protocols plasma-wayland-protocols \
  fonts-noto-core && rm -rf /var/lib/apt/lists/*
# KWin asks for a scheduling right that containers do not give.
RUN cp /usr/bin/kwin_wayland /tmp/k && mv /tmp/k /usr/bin/kwin_wayland
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends curl && rm -rf /var/lib/apt/lists/*
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends i3-wm && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 1000 u && mkdir -m 1777 -p /tmp/.X11-unix
USER u

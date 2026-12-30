#!/bin/sh
# icons.sh DIR : puts Spee's icons into DIR/hicolor, where desktops look for them (DIR is e.g. /usr/share/icons).
set -eu
from=$(dirname "$0")/../packaging/icons
for s in 16 22 24 32 48 64 128 256 512; do
  mkdir -p "$1/hicolor/${s}x$s/apps"
  install -m 644 "$from/$s.png" "$1/hicolor/${s}x$s/apps/org.spee.Spee.png"
done
mkdir -p "$1/hicolor/scalable/apps" "$1/hicolor/symbolic/apps"
install -m 644 "$from/org.spee.Spee.svg" "$1/hicolor/scalable/apps/"
install -m 644 "$from/org.spee.Spee-symbolic.svg" "$1/hicolor/symbolic/apps/"

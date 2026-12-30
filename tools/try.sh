#!/bin/sh
# Runs Spee on this desktop until Ctrl+C. The app entry it needs is removed again afterwards.
set -eu
cd "$(dirname "$0")/.."
entry="${XDG_DATA_HOME:-$HOME/.local/share}/applications/org.spee.Spee.desktop"
[ -e "$entry" ] && { echo "$entry already exists."; exit 1; }
trap 'rm -f "$entry"' EXIT
trap 'exit 0' INT TERM
mkdir -p "$(dirname "$entry")"
printf '[Desktop Entry]\nType=Application\nName=Spee\nExec=%s\nIcon=audio-input-microphone\nNoDisplay=true\n' "$PWD/target/release/spee" > "$entry"
sleep 1
echo "Accept the shortcut, click into any text field, press Super+Z and speak. Ctrl+C here stops Spee."
SPEE_DEBUG=1 SPEE_MODELS="$PWD/models" target/release/spee

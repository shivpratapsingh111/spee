#!/bin/sh
# Prints the credits and the licence text of every library in the program.
set -eu
cd "$(dirname "$0")/.."
cat packaging/CREDITS
tools/cargo.sh tree --locked -e normal --prefix none --format '{p}|{l}' | sed 's/ (\*)//; s/ (proc-macro)//' | sort -u | grep -v '^spee \|^tinyasr ' | while IFS='|' read -r p l; do
  name=${p%% *}; version=${p#* v}; version=${version%% *}
  printf '\n\n======== %s %s, %s ========\n' "$name" "$version" "$l"
  found=
  for f in .cargo-home/registry/src/*/"$name-$version"/LICEN[SC]E* .cargo-home/registry/src/*/"$name-$version"/COPYING*; do
    [ -f "$f" ] && { cat "$f"; found=1; }
  done
  [ -n "$found" ] || echo "(The library ships no licence file. It is published under: $l)"
done
echo
echo "======== Silero VAD, MIT ========"
sed 's/^Copyright.*/Copyright (c) 2020-present Silero Team/' packaging/MIT

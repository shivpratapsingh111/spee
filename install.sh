#!/bin/sh
# Installs Spee for you alone, without a password:
#   curl -fsSL https://raw.githubusercontent.com/shivpratapsingh111/spee/main/install.sh | sh
# Everything goes into ~/.local/share/spee, plus a menu entry with its icons, an autostart entry and the command ~/.local/bin/spee.
# Remove it with: spee --uninstall
set -eu

main() {
  from=${SPEE_FROM:-https://github.com/shivpratapsingh111/spee/releases/latest/download}
  data=${XDG_DATA_HOME:-$HOME/.local/share}
  config=${XDG_CONFIG_HOME:-$HOME/.config}
  root=$data/spee

  fail() { echo "Spee was not installed: $1" >&2; exit 1; }
  [ "$(id -u)" != 0 ] || fail "run this as yourself, not as root."
  arch=$(uname -m)
  case $arch in x86_64 | aarch64) ;; *) fail "there is no version for $arch processors." ;; esac
  if command -v curl > /dev/null; then get() { curl -fL --progress-bar -o "$2" "$1"; }
  elif command -v wget > /dev/null; then get() { wget -q --show-progress -O "$2" "$1"; }
  else fail "it needs curl or wget."; fi

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  echo "Downloading Spee (about 40 MB)"
  get "$from/spee-$arch.tar.gz" "$tmp/spee-$arch.tar.gz" || fail "the download failed."
  get "$from/SHA256SUMS" "$tmp/SHA256SUMS" 2> /dev/null || fail "the download failed."
  (cd "$tmp" && grep " spee-$arch.tar.gz\$" SHA256SUMS | sha256sum -c - > /dev/null 2>&1) || fail "the download is damaged. Try again."
  tar -xzf "$tmp/spee-$arch.tar.gz" -C "$tmp" --no-same-owner

  if ! said=$("$tmp/spee/spee" --version 2>&1); then
    case $said in
      *GLIBC*) fail "this Linux version is too old. Spee needs one from 2022 or later." ;;
      *libpulse*) fail "the sound library is missing. Install libpulse0 (Debian, Ubuntu), pulseaudio-libs (Fedora) or libpulse (Arch) and try again." ;;
      *) fail "$said" ;;
    esac
  fi
  version=${said#spee }

  # Everything is copied next to the old version first, so a full disk or an interruption breaks nothing.
  mkdir -p "$root/versions" "$data/applications" "$config/autostart" "$HOME/.local/bin"
  rm -rf "$root/versions/.new" "$root/versions/.old" "$root/bad"
  cp -r "$tmp/spee" "$root/versions/.new" || { rm -rf "$root/versions/.new"; fail "the disk is full."; }
  sync
  [ -x "$root/current/spee" ] && "$root/current/spee" --quit 2> /dev/null || true
  old=$(readlink "$root/current" 2> /dev/null || true)
  [ ! -e "$root/versions/$version" ] || mv "$root/versions/$version" "$root/versions/.old"
  mv "$root/versions/.new" "$root/versions/$version"
  # An older version stays as the one to go back to.
  [ -z "$old" ] || [ "$old" = "versions/$version" ] || ln -sfn "$old" "$root/previous"
  ln -sfn "versions/$version" "$root/current"
  rm -rf "$root/versions/.old"
  ln -sf "$root/current/spee" "$HOME/.local/bin/spee"
  for f in org.spee.Spee org.spee.InputMethod; do
    sed "s|@SPEE@|$root/current/spee|" "$root/current/$f.desktop" > "$data/applications/$f.desktop"
  done
  # The new date makes desktops look again.
  mkdir -p "$data/icons/hicolor"
  cp -r "$root/current/icons/hicolor/." "$data/icons/hicolor/"
  touch "$data/icons/hicolor"
  # Unless the user switched it off in Spee's window.
  grep -qs '^Hidden=true' "$config/autostart/org.spee.Spee.desktop" ||
    sed "s|@SPEE@|$root/current/spee|" "$root/current/autostart.desktop" > "$config/autostart/org.spee.Spee.desktop"

  if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
    # Once more, in case the old copy still ended a moment ago.
    sleep 1
    setsid "$root/current/spee" < /dev/null > /dev/null 2>&1 &
    echo "Spee $version is installed and running. Press Super+Z and speak."
  else
    echo "Spee $version is installed. It starts when you log in to your desktop."
  fi
}

# Nothing runs before the whole script has arrived.
main

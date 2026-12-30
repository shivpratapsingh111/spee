#!/bin/sh
# Builds what a release needs into dist/: an archive and a .deb for each kind of processor.
# package.sh [x86_64] [aarch64]   both by default
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p dist
tools/fetch-models.sh
tools/licences.sh > dist/LICENCES
for arch in ${@:-x86_64 aarch64}; do
  case $arch in x86_64) deb=amd64 ;; aarch64) deb=arm64 ;; *) echo "unknown: $arch"; exit 1 ;; esac
  tools/cargo.sh build --release --locked --target "$arch-unknown-linux-gnu"
  bin=target/$arch-unknown-linux-gnu/release/spee
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT

  # The archive: one folder with the program, its models and the notices.
  d=$t/spee; mkdir -p "$d/models"
  install -m 755 "$bin" "$d/spee"
  install -m 644 models/en-ru-uk.tzf models/silero_vad.onnx models/tinypar.tpar "$d/models/"
  install -m 644 packaging/*.desktop LICENSE dist/LICENCES "$d/"
  tools/icons.sh "$d/icons"
  tar --owner=0 --group=0 --numeric-owner --sort=name -C "$t" -czf "dist/spee-$arch.tar.gz" spee

  # The Debian package.
  p=$t/deb; mkdir -p "$p/DEBIAN" "$p/usr/bin" "$p/usr/lib/spee/models" "$p/usr/share/applications" "$p/etc/xdg/autostart" "$p/usr/share/doc/spee"
  install -m 755 "$bin" "$p/usr/lib/spee/spee"
  install -m 644 "$d"/models/* "$p/usr/lib/spee/models/"
  ln -s ../lib/spee/spee "$p/usr/bin/spee"
  for f in org.spee.Spee org.spee.InputMethod; do sed 's|@SPEE@|/usr/bin/spee|' packaging/$f.desktop > "$p/usr/share/applications/$f.desktop"; done
  sed 's|@SPEE@|/usr/bin/spee|' packaging/autostart.desktop > "$p/etc/xdg/autostart/org.spee.Spee.desktop"
  tools/icons.sh "$p/usr/share/icons"
  install -m 644 dist/LICENCES "$p/usr/share/doc/spee/copyright"
  echo /etc/xdg/autostart/org.spee.Spee.desktop > "$p/DEBIAN/conffiles"
  cat > "$p/DEBIAN/control" <<C
Package: spee
Version: $version
Architecture: $deb
Maintainer: Spee <https://github.com/shivpratapsingh111/spee/issues>
Installed-Size: $(du -sk "$p/usr" | cut -f1)
Depends: libc6 (>= 2.35), libpulse0, libfontconfig1 | fontconfig
Recommends: ibus, curl | wget
Section: utils
Priority: optional
Homepage: https://github.com/shivpratapsingh111/spee
Description: On-device dictation in English and many other languages
 Press Super+Z, speak, and the text is in the app you were already using.
 Speech never leaves the computer.
C
  cat > "$p/DEBIAN/prerm" <<'C'
#!/bin/sh
# Running copies put the desktop's settings back when they are asked to stop.
[ "$1" = remove ] && pkill -TERM -x spee || true
C
  chmod 755 "$p/DEBIAN/prerm"
  dpkg-deb --root-owner-group -Zxz --build "$p" "dist/spee_${version}_$deb.deb" > /dev/null
  rm -rf "$t"
done
echo "$version" > dist/version
(cd dist && sha256sum spee-*.tar.gz spee_"$version"_*.deb > SHA256SUMS)
ls -l dist

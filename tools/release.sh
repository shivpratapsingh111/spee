#!/bin/sh
# Prepares a release in dist/. The signing key stays on this computer, protected by your password; without it nobody
# can send updates to Spee's users. Back up the key file: if it is lost, installed copies can't be updated any more.
set -eu
cd "$(dirname "$0")/.."
keys=${SPEE_KEYS:-$HOME/.config/spee-release}
docker image inspect spee-sign > /dev/null 2>&1 || docker build -q -t spee-sign build/sign > /dev/null
sign() { docker run --rm -it -u "$(id -u):$(id -g)" -v "$keys:/keys" -v "$PWD/dist:/dist" -w /dist spee-sign minisign "$@"; }

if [ ! -f "$keys/spee.key" ]; then
  echo "First release: making your signing key. Choose a password you will remember."
  mkdir -p "$keys" dist; chmod 700 "$keys"
  sign -G -p /keys/spee.pub -s /keys/spee.key
fi
if ! cmp -s "$keys/spee.pub" build/spee.pub; then
  cp "$keys/spee.pub" build/spee.pub
  echo "The public half is now in build/spee.pub. Commit it, then run this again:"
  echo "  git add build/spee.pub && git commit -m 'Add the public key for updates' && git push"
  exit 1
fi
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "Commit or undo your changes first."; exit 1; }

rm -rf dist
tools/package.sh
tests/install/clean.sh
version=$(cat dist/version)
for arch in x86_64 aarch64; do
  echo "Signing for $arch"
  sign -S -s /keys/spee.key -t "spee $version $arch" -m "spee-$arch.tar.gz"
done
rm dist/LICENCES
echo
echo "Ready. To publish version $version:"
echo "  1. git tag v$version && git push origin v$version"
echo "  2. Open https://github.com/shivpratapsingh111/spee/releases/new?tag=v$version"
echo "  3. Drop every file from $PWD/dist onto the page and press Publish release"

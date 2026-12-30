#!/bin/bash
# Builds two test versions that trust a throwaway key and look for updates on this computer. Result: tests/run/update/
set -eu
cd "$(dirname "$0")/../.."; O=$PWD/tests/run/update; rm -rf "$O"; mkdir -p "$O"
docker image inspect spee-sign > /dev/null 2>&1 || docker build -q -t spee-sign build/sign
sign() { docker run --rm -u "$(id -u):$(id -g)" -v "$O:/o" -w /o spee-sign minisign "$@" > /dev/null; }
sign -G -W -p key.pub -s key.sec; sign -G -W -p other.pub -s other.sec
export SPEE_UPDATE_KEY=$(tail -1 "$O/key.pub") SPEE_UPDATE_FROM=http://127.0.0.1:8099
for v in 0.1.0 0.1.1; do SPEE_TEST_VERSION=$v tools/cargo.sh build --release --target-dir "target/test-$v" & done 2> /dev/null; wait
pack() { # version program
  d=$O/$1/spee; mkdir -p "$d"; cp "$2" "$d/spee"; chmod 755 "$d/spee"; cp -r models packaging/*.desktop "$d/"; tools/icons.sh "$d/icons"
  tar -C "$O/$1" -czf "$O/$1/spee-x86_64.tar.gz" spee; rm -r "$d"; echo "$1" > "$O/$1/version"; (cd "$O/$1"; sha256sum spee-x86_64.tar.gz > SHA256SUMS)
}
printf '#!/bin/sh\n[ "$1" = --version ] && echo spee 0.1.2 && exit\nexit 1\n' > "$O/broken"
pack 0.1.0 target/test-0.1.0/release/spee; pack 0.1.1 target/test-0.1.1/release/spee; pack 0.1.2 "$O/broken"
for v in 0.1.1 0.1.2; do sign -S -s key.sec -t "spee $v x86_64" -m "$v/spee-x86_64.tar.gz"; done
# Wrong ones: another key, and a rightly signed old version passed off as new.
mkdir "$O/forged" "$O/replayed"; cp "$O"/0.1.1/* "$O/forged"; cp "$O"/0.1.1/* "$O/replayed"; echo 0.1.9 > "$O/replayed/version"
rm "$O/forged/spee-x86_64.tar.gz.minisig"; sign -S -s other.sec -t "spee 0.1.1 x86_64" -m forged/spee-x86_64.tar.gz
rm "$O"/*.sec

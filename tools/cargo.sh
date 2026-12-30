#!/bin/sh
# Runs cargo in the build container, so nothing has to be installed on this computer.
# It borrows this computer's fonts, for the tests that draw.
set -eu
cd "$(dirname "$0")/.."
docker image inspect spee-build:3 >/dev/null 2>&1 || docker build -q -t spee-build:3 build
exec docker run --rm -u "$(id -u):$(id -g)" -e SPEE_UPDATE_KEY -e SPEE_UPDATE_FROM -e SPEE_TEST_VERSION -e CARGO_HOME=/w/.cargo-home -v "$PWD:/w" -v /usr/share/fonts:/usr/share/fonts:ro -v /etc/fonts:/etc/fonts:ro -w /w spee-build:3 cargo "$@"

#!/bin/sh
# Runs cargo in the build container, so nothing has to be installed on this computer.
set -eu
cd "$(dirname "$0")/.."
docker image inspect spee-build:2 >/dev/null 2>&1 || docker build -q -t spee-build:2 build
exec docker run --rm -u "$(id -u):$(id -g)" -e CARGO_HOME=/w/.cargo-home -v "$PWD:/w" -w /w spee-build:2 cargo "$@"

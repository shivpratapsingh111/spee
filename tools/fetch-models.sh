#!/bin/sh
# Downloads the three model files from the pinned TinyASR commit and checks them against models.sha256.
set -eu
cd "$(dirname "$0")/.."
base=https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models
mkdir -p models
sha256sum -c --quiet models.sha256 2>/dev/null && exit 0
for f in en-ru-uk.tzf silero_vad.onnx tinypar.tpar; do
  curl -fsSL "$base/$f.gz" | gzip -d > "models/$f.part"
  mv "models/$f.part" "models/$f"
done
sha256sum -c --quiet models.sha256

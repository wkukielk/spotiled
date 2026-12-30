#!/bin/sh
set -euo pipefail

VERSION=`cat Cargo.toml | sed -nE 's/^version = "(.*)"/\1/p' | head -n 1`

cargo build --release
mkdir -p publish
cp target/release/controller publish

vpk pack \
  --packId spotiled-controller \
  --packTitle "spotiled controller" \
  --packVersion "$VERSION" \
  --packDir publish \
  --mainExe controller \
  --icon assets/icon.png

rm -rf publish

#!/bin/sh
# Fetch the tiny 3-piece Syzygy fixture used by the unit tests.
# Source: https://tablebase.lichess.ovh/tables/standard/ (CC0-1.0).
set -eu
out="${1:-tests/fixtures/syzygy-3}"
base="https://tablebase.lichess.ovh/tables/standard"
mkdir -p "$out"
for stem in KQvK KRvK KBvK KNvK KPvK; do
  curl -fsSL "$base/3-4-5-wdl/$stem.rtbw" -o "$out/$stem.rtbw"
  curl -fsSL "$base/3-4-5-dtz/$stem.rtbz" -o "$out/$stem.rtbz"
done
echo "Fetched 3-piece Syzygy fixture into $out"

#!/usr/bin/env bash
# Downloads the sherpa-onnx native libraries and checks them against pinned hashes.
# Cargo reads them from third_party/sherpa-onnx (.cargo/config.toml); a build fails
# if they are missing, because the crate's own download is not checked.
# When bumping the crate version, update the version and both hashes here.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

version=2.0.4
base_url="https://github.com/k2-fsa/sherpa-onnx/releases/download/v${version}"
destination="third_party/sherpa-onnx"
mkdir -p "$destination"
temporary="$(mktemp "$destination/.download.XXXXXX")"
trap 'rm -f "$temporary"' EXIT

matches() { echo "$2  $1" | sha256sum --check --status; }

fetch() {
  local target="$destination/$1" expected="$2"
  if [[ -f "$target" ]] && matches "$target" "$expected"; then
    echo "Already verified: $1"
    return
  fi
  curl --fail --location --silent --show-error --proto '=https' --output "$temporary" "$base_url/$1"
  if ! matches "$temporary" "$expected"; then
    echo "Checksum mismatch, not installed: $1" >&2
    exit 1
  fi
  mv -f "$temporary" "$target"
  echo "Fetched and verified: $1"
}

linux() { fetch "sherpa-onnx-v${version}-linux-x64-static-lib.tar.bz2" 26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed; }
android() { fetch "sherpa-onnx-v${version}-android.tar.bz2" f173fd0253aba5a2258816a72dc2789e34f9a7ac27d29994e347adb9bdfe7305; }

case "${1:-all}" in
  linux) linux ;;
  android) android ;;
  all) linux; android ;;
  *) echo "usage: $0 [linux|android]" >&2; exit 2 ;;
esac

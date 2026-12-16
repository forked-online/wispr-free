#!/usr/bin/env bash
# Checks that an APK has exactly our five arm64 libraries and works on phones with 16 KB pages.
set -euo pipefail

apk=${1:?usage: check-apk.sh <apk>}
build_tools="$ANDROID_HOME/build-tools/36.0.0"
readelf="$ANDROID_HOME/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"
expected="lib/arm64-v8a/libjnidispatch.so
lib/arm64-v8a/libonnxruntime.so
lib/arm64-v8a/libsherpa-onnx-c-api.so
lib/arm64-v8a/libwispr_android.so
lib/arm64-v8a/libwispr_app_lib.so"

fail() { echo "FAIL: $*" >&2; exit 1; }

found=$(unzip -Z1 "$apk" | grep '\.so$' | LC_ALL=C sort)
diff <(echo "$expected") <(echo "$found") || fail "native libraries differ from the expected list"

"$build_tools/zipalign" -c -P 16 4 "$apk" || fail "not aligned to 16 KB inside the zip"

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
unzip -q "$apk" 'lib/*' -d "$dir"
for lib in "$dir"/lib/arm64-v8a/*.so; do
  alignments=$("$readelf" -lW "$lib" | awk '$1 == "LOAD" { print $NF }')
  [[ -n $alignments ]] || fail "$(basename "$lib") has no LOAD segments"
  for alignment in $alignments; do
    ((alignment >= 0x4000)) || fail "$(basename "$lib") LOAD alignment $alignment is below 16 KB"
  done
  echo "ok $(basename "$lib") $(stat -c %s "$lib") bytes"
done

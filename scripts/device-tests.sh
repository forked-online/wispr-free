#!/usr/bin/env bash
# Runs the instrumented dictation tests on the one connected phone. See docs/agent-context/device-test.md.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
setting=enabled_accessibility_services

fail() { echo "FAIL: $*" >&2; exit 1; }

command -v adb >/dev/null || fail "adb is not on the PATH"
devices=$(adb devices)
mapfile -t serials < <(awk 'NR > 1 && $2 == "device" { print $1 }' <<< "$devices")
((${#serials[@]} == 1)) || fail "need exactly one connected phone, found ${#serials[@]}. adb says:
$devices"
export ANDROID_SERIAL=${serials[0]}

# The tests put this setting back themselves; this covers a run that crashes or is stopped.
services=$(adb shell settings get secure "$setting")
restore() {
  if [[ -z $services || $services == null ]]; then
    adb shell settings delete secure "$setting" >/dev/null
  else
    adb shell "settings put secure $setting '$services'"
  fi || echo "WARNING: turn your accessibility services on again by hand; they were: $services" >&2
}
trap restore EXIT

echo "Keep the phone unlocked and don't touch it."
(cd "$root/spikes/android-a11y" && ./gradlew :testbed:installDebug)
result=0
(cd "$root/android" && ./gradlew :dictation:connectedDebugAndroidTest) || result=$?
echo "Report: $root/android/dictation/build/reports/androidTests/connected/debug/index.html"
exit "$result"

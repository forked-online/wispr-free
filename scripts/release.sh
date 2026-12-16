#!/usr/bin/env bash
# The steps of .github/workflows/release.yml that can also run on your own machine.
#   release.sh check  <tag>                        the tag fits the version files, and a tested phone is listed
#   release.sh sign   <keystore> <unsigned> <apk>  needs ANDROID_KEY_ALIAS and ANDROID_KEYSTORE_PASSWORD
#   release.sh verify <apk>                        signed by the certificate in ANDROID_CERT_SHA256, and no other
#   release.sh notes  <tag> <SHA256SUMS>           prints the release notes; needs ANDROID_CERT_SHA256
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

fail() { echo "FAIL: $*" >&2; exit 1; }
apksigner() { "$ANDROID_HOME/build-tools/36.0.0/apksigner" "$@"; }

version_of() {
  # Three plain numbers below 1000: anything else could repeat a versionCode (docs/release.md).
  [[ $1 =~ ^v([0-9]+\.[0-9]{1,3}\.[0-9]{1,3})$ ]] || fail "tag '$1' is not like v1.2.3"
  echo "${BASH_REMATCH[1]}"
}

tested_phones() {
  local line
  while IFS= read -r line; do
    [[ $line == "$1:"*[![:space:]]* ]] && echo "- ${line#"$1:"}" | tr -s ' '
  done < "$root/docs/tested-devices.txt"
  return 0
}

# apksigner prints plain lowercase hex, keytool prints capitals with colons. Accept both.
expected_fingerprint() {
  local hex
  hex=$(tr -d ': \n' <<< "${ANDROID_CERT_SHA256:?is not set}" | tr '[:upper:]' '[:lower:]')
  [[ $hex =~ ^[0-9a-f]{64}$ ]] || fail "ANDROID_CERT_SHA256 is not a SHA-256 fingerprint"
  echo "$hex"
}

check() {
  local version tauri cargo
  version=$(version_of "$1")
  tauri=$(jq -r .version "$root/app/src-tauri/tauri.conf.json")
  cargo=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml")
  [[ $tauri == "$version" ]] || fail "tag $1, but tauri.conf.json has version $tauri"
  [[ $cargo == "$version" ]] || fail "tag $1, but Cargo.toml has version $cargo"
  [[ -n $(tested_phones "$version") ]] || fail "docs/tested-devices.txt has no tested phone for $version"
  echo "ok version $version"
}

sign() {
  apksigner sign --ks "$1" --ks-key-alias "${ANDROID_KEY_ALIAS:?is not set}" \
    --ks-pass env:ANDROID_KEYSTORE_PASSWORD --v4-signing-enabled false --out "$3" "$2"
}

verify() {
  local expected certificates found
  expected=$(expected_fingerprint)
  certificates=$(apksigner verify --print-certs "$1") || fail "the signature of $1 is not valid"
  found=$(sed -n 's/^.*certificate SHA-256 digest: //p' <<< "$certificates" | sort -u)
  [[ $found == "$expected" ]] || fail "signed by ${found:-nobody}, expected $expected"
  echo "ok signed by $found"
}

notes() {
  local version phones fingerprint text
  version=$(version_of "$1")
  phones=$(tested_phones "$version")
  [[ -n $phones ]] || fail "docs/tested-devices.txt has no tested phone for $version"
  fingerprint=$(expected_fingerprint)
  [[ -s $2 ]] || fail "$2 is empty"
  text=$(< "$root/.github/release-notes.md")
  text=${text//'{{VERSION}}'/"$version"}
  text=${text//'{{TESTED}}'/"$phones"}
  text=${text//'{{CHECKSUMS}}'/"$(< "$2")"}
  text=${text//'{{FINGERPRINT}}'/"$fingerprint"}
  [[ $text != *'{{'* ]] || fail "release-notes.md has a field this script doesn't fill"
  echo "$text"
}

case "${1:-} $#" in
  "check 2" | "sign 4" | "verify 2" | "notes 3") "$@" ;;
  *) sed -n '3,6s/^# *//p' "$0" >&2; exit 2 ;;
esac

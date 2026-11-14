#!/usr/bin/env bash
# =============================================================================
# BREAD — APK asset provenance audit.
#
# Fails unless every file under assets/ in the APK:
#   1. lives under assets/fixtures/ (BREAD-authored test fixtures), and
#   2. is byte-identical to the corresponding source file in
#      tests/reference/assets/.
#
# This is the licensing boundary: Mojang Bedrock Samples assets are local
# study material and must never enter a distributable APK.
#
# Usage: scripts/verify-apk-assets.sh out/bread-x86_64-debug.apk
# =============================================================================
set -euo pipefail

APK="${1:-}"
[ -n "$APK" ] || { echo "usage: $0 <apk>" >&2; exit 2; }
[ -f "$APK" ] || { echo "missing APK: $APK" >&2; exit 2; }
command -v unzip >/dev/null || { echo "missing unzip(1)" >&2; exit 2; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REFERENCE="$REPO_ROOT/tests/reference/assets"

mapfile -t ASSETS < <(unzip -Z1 "$APK" | grep '^assets/' || true)
[ "${#ASSETS[@]}" -gt 0 ] || { echo "FAIL: APK contains no assets" >&2; exit 1; }

fail=0
for asset in "${ASSETS[@]}"; do
  rel="${asset#assets/}"
  case "$rel" in
    fixtures/*) ;;
    *)
      echo "FAIL: forbidden asset outside fixtures/: $asset" >&2
      fail=1
      continue
      ;;
  esac
  src="$REFERENCE/$rel"
  if [ ! -f "$src" ]; then
    echo "FAIL: no BREAD source for $asset" >&2
    fail=1
    continue
  fi
  if ! cmp -s <(unzip -p "$APK" "$asset") "$src"; then
    echo "FAIL: $asset differs from $src" >&2
    fail=1
  fi
done

[ "$fail" -eq 0 ] || exit 1
echo "APK asset audit: ${#ASSETS[@]} files, all BREAD-authored fixtures, byte-identical"

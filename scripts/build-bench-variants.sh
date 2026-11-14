#!/usr/bin/env bash
# =============================================================================
# BREAD — build reproducible sky/fog benchmark APK variants.
#
# Creates four arm64 APKs from identical source/rendering code, differing only
# in the fixture lighting profile:
#
#   reference   sky on,  fog on   (production-like)
#   sky_only    sky on,  fog off
#   fog_only    sky off, fog on
#   baseline    sky off, fog off
#
# The fixture file is restored even if a build fails. The standard production
# build is unchanged; these APKs are diagnostics for physical-device testing.
#
# Usage: scripts/build-bench-variants.sh [arm64|x86_64] [more ABIs...]
# Output: out/bench-<variant>-<abi>-debug.apk (+ sha256 printed)
# =============================================================================
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [ "$#" -eq 0 ]; then ABIS=(arm64); else ABIS=("$@"); fi
LIGHTING="tests/reference/assets/fixtures/lighting.json"
BACKUP="$(mktemp)"
cp "$LIGHTING" "$BACKUP"
restore() {
  cp "$BACKUP" "$LIGHTING"
  rm -f "$BACKUP"
}
trap restore EXIT INT TERM

set_profile() {
  local sky="$1" density="$2"
  python3 - "$sky" "$density" <<'PY'
import json, sys
p = "tests/reference/assets/fixtures/lighting.json"
d = json.load(open(p))
w = d["bread:world_lighting"]
w["sky"]["enabled"] = sys.argv[1] == "true"
w["fog"]["density"] = float(sys.argv[2])
open(p, "w").write(json.dumps(d, indent=4) + "\n")
PY
}

declare -A SKY=( [reference]=true  [sky_only]=true  [fog_only]=false [baseline]=false )
declare -A FOG=( [reference]=0.55  [sky_only]=0.0   [fog_only]=0.55  [baseline]=0.0   )

for ABI in "${ABIS[@]}"; do
  for VARIANT in reference sky_only fog_only baseline; do
    echo "=== [$ABI] benchmark variant: $VARIANT (sky=${SKY[$VARIANT]}, fog=${FOG[$VARIANT]}) ==="
    set_profile "${SKY[$VARIANT]}" "${FOG[$VARIANT]}"
    ./scripts/build-android.sh "$ABI" >/tmp/bread-bench-build-$VARIANT-$ABI.log 2>&1
    cp "out/bread-$ABI-debug.apk" "out/bench-$VARIANT-$ABI-debug.apk"
    printf '    %s  %s\n' "$(sha256sum "out/bench-$VARIANT-$ABI-debug.apk" | cut -d' ' -f1)" "out/bench-$VARIANT-$ABI-debug.apk"
  done
done

restore
trap - EXIT INT TERM
if ! git diff --quiet -- "$LIGHTING"; then
  echo "ERROR: fixture lighting.json was not restored" >&2
  exit 1
fi
echo "Benchmark variants built. Fixture lighting restored to the committed profile."

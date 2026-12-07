#!/usr/bin/env bash
set -euo pipefail
SPECS_DIR="$(dirname "$0")/../docs/specs"
REQUIRED_SECTIONS=("Data Model" "API Surface" "Test Plan" "Coverage")
FAILURES=()
for spec in "$SPECS_DIR"/*.md; do
  [ -f "$spec" ] || continue
  name="$(basename "$spec")"
  for section in "${REQUIRED_SECTIONS[@]}"; do
    if ! grep -qiE "^##[[:space:]]+[0-9]*\.?[[:space:]]*${section}" "$spec"; then
      FAILURES+=("$name: missing '$section'")
    fi
  done
done
if [ ${#FAILURES[@]} -gt 0 ]; then
  echo "FAIL: spec completeness check failed" >&2
  for f in "${FAILURES[@]}"; do echo "  - $f" >&2; done
  exit 1
fi
echo "OK: all specs have required sections"
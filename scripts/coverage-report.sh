#!/usr/bin/env bash
# BL4631: Coverage report — parses docs/COVERAGE.md and prints summary stats.
# Exit 0 if summary section exists and contains counts; exit 1 otherwise.
# Designed to run in CI without dependencies beyond coreutils + grep.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
COVERAGE="$REPO_ROOT/docs/COVERAGE.md"

if [ ! -f "$COVERAGE" ]; then
 echo "ERROR: $COVERAGE not found" >&2
 exit 1
fi

# Extract summary line
SUMMARY_LINE=$(grep '^\*\*Total rows:\*\*' "$COVERAGE" | head -1)
if [ -z "$SUMMARY_LINE" ]; then
 echo "ERROR: no summary line found in $COVERAGE" >&2
 exit 1
fi

echo "=== Sankasi Platform Coverage Report ==="
echo ""
echo "$SUMMARY_LINE"
echo ""

# Count statuses from data rows
DONE_COUNT=$(grep -c '| done |' "$COVERAGE" || true)
PARTIAL_COUNT=$(grep -c '| partial |' "$COVERAGE" || true)
PLANNED_COUNT=$(grep -c '| planned |' "$COVERAGE" || true)
TOTAL=$((DONE_COUNT + PARTIAL_COUNT + PLANNED_COUNT))

echo "--- Overall ---"
printf " Done: %3d (%d%%)\n" "$DONE_COUNT" "$((DONE_COUNT * 100 / TOTAL))"
printf " Partial: %3d\n" "$PARTIAL_COUNT"
printf " Planned: %3d\n" "$PLANNED_COUNT"
printf " Total: %3d\n" "$TOTAL"
echo ""

# Extract vendor table (only lines starting with "| Salesforce" or "| SAP")
echo "--- By Vendor ---"
printf " %-12s %5s %5s %7s %7s %6s\n" "Vendor" "Rows" "Done" "Partial" "Planned" "% Done"
grep '^| Salesforce\|^| SAP' "$COVERAGE" | while IFS='|' read -r _ vendor rows done_c partial_c planned_c pct _; do
 vendor=$(echo "$vendor" | xargs)
 rows=$(echo "$rows" | xargs)
 done_c=$(echo "$done_c" | xargs)
 partial_c=$(echo "$partial_c" | xargs)
 planned_c=$(echo "$planned_c" | xargs)
 pct=$(echo "$pct" | xargs)
 printf " %-12s %5s %5s %7s %7s %6s\n" "$vendor" "$rows" "$done_c" "$partial_c" "$planned_c" "$pct"
done
echo ""

# Extract engine table — get line number of "### By Engine", then read until next ### or ---
echo "--- By Engine ---"
printf " %-8s %5s %5s %7s %7s %6s\n" "Engine" "Rows" "Done" "Partial" "Planned" "% Done"
ENGINE_START=$(grep -n '^### By Engine' "$COVERAGE" | head -1 | cut -d: -f1)
if [ -n "$ENGINE_START" ]; then
 # Read lines after the section header, table header, and separator (skip 3 lines)
 tail -n +"$((ENGINE_START + 3))" "$COVERAGE" | while IFS= read -r line; do
 # Stop at next section header or separator
 case "$line" in
 '###'*|'---'*) break ;;
 esac
 # Only process table data rows
 case "$line" in
 '| '*)
 # Skip separator rows
 case "$line" in
 '|---'*) continue ;;
 esac
 IFS='|' read -r _ engine rows done_c partial_c planned_c pct _ <<< "$line"
 engine=$(echo "$engine" | xargs)
 [ -z "$engine" ] && continue
 rows=$(echo "$rows" | xargs)
 done_c=$(echo "$done_c" | xargs)
 partial_c=$(echo "$partial_c" | xargs)
 planned_c=$(echo "$planned_c" | xargs)
 pct=$(echo "$pct" | xargs)
 printf " %-8s %5s %5s %7s %7s %6s\n" "$engine" "$rows" "$done_c" "$partial_c" "$planned_c" "$pct"
 ;;
 esac
 done
fi
echo ""

# List crates with tests (done status)
echo "--- Crates with Tests (done rows) ---"
grep '| done |' "$COVERAGE" | sed 's/.*`\([^`]*\)`.*/\1/' | sort -u | while read -r crate; do
 count=$(grep "| done |" "$COVERAGE" | grep -c "\`${crate}\`" || true)
 printf " %-25s %3d rows\n" "$crate" "$count"
done

echo ""
echo "Report generated: $(date -u '+%Y-%m-%d %H:%M UTC')"
echo "Source: docs/COVERAGE.md"
exit 0
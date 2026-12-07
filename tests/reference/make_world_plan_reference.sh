#!/usr/bin/env bash
# Golden for parity row 183 (World grind, the per-clip decision). Oracle, 2026-12-07.
#
# Runs the decision lines of scripts/grinds/world_grind.sh on tests/reference/world_plan_manifest.jsonl
# (a fixture manifest, not the real downloads/world corpus) and writes world_plan_golden.tsv, one row
# per manifest row:  slug, tradition, harvest_pattern, quarantined, speech_verdict, status, pattern, amc
# status is GRIND or EXCLUDED, decided by the shell's own jq select. amc carries the cksum seed.
#
# Substitutions, named: the pairing table is world_pattern_table_golden.tsv (the output of
# `scripts/world_harvest.py --patterns`, captured live) instead of running the harvester; the
# [ -s "$clip" ] check, ffprobe, render and verify steps are not run (the fixture clips are not on
# disk and those steps are not ported). Each copied shell line is checked to appear verbatim in
# world_grind.sh first, so the copy cannot drift silently.
#
# usage: bash tests/reference/make_world_plan_reference.sh
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SCRIPT="$ROOT/scripts/grinds/world_grind.sh"
MANIFEST="$HERE/world_plan_manifest.jsonl"
TABLE="$HERE/world_pattern_table_golden.tsv"
OUT="$HERE/world_plan_golden.tsv"

verbatim=(
  '  cur=$(printf '"'"'%s\n'"'"' "$PATTAB" | awk -F'"'"'\t'"'"' -v t="$tradition" '"'"'$1==t{print $2; exit}'"'"')'
  '  [ -n "$cur" ] && pattern="$cur"'
  '  if [ "$pattern" = "euclid" ]; then'
  '    amc="m q snap s 0.95 env 12"'
  '  else'
  '    amc="m q pat $pattern snap s 0.95 env 12"'
  '  fi'
  '  seed=$(printf '"'"'%s'"'"' "$slug" | cksum | cut -d'"'"' '"'"' -f1)'
  '  amc="$amc seed $((seed % 9000 + 1000))"'
  '  [ -n "${ONLY:-}" ] && [ "$tradition" != "$ONLY" ] && continue'
  'while IFS=$'"'"'\t'"'"' read -r slug clip pattern tradition region licence kind ident basis title; do'
  'excluded=$(jq -r '"'"'select(.quarantined or (.speech_verdict == "speech")) | .slug'"'"' "$MANIFEST" | wc -l)'
)
for line in "${verbatim[@]}"; do
  grep -Fxq -- "$line" "$SCRIPT" || { echo "DRIFT: not verbatim in world_grind.sh: $line" >&2; exit 1; }
done

PATTAB="$(cat "$TABLE")"
EXCL_SELECT='select(.quarantined or (.speech_verdict == "speech"))'
KEEP_SELECT='select((.quarantined|not) and (.speech_verdict != "speech"))'
FIELDS='[.slug,.clip,.pattern,.tradition,.region,(.licenceurl//"georgeblood: collection-level PD claim, no per-item licence"),.licence_kind,.identifier,.match_basis,(.title|tostring)]|@tsv'
INPUTS='[.slug, .tradition, .pattern, ((.quarantined // false)|tostring), (.speech_verdict // "")] | @tsv'

{
  # Kept rows: the shell's own loop, minus the render steps. Each row prints its decision.
  while IFS=$'\t' read -r slug clip pattern tradition region licence kind ident basis title; do
    cur=$(printf '%s\n' "$PATTAB" | awk -F'\t' -v t="$tradition" '$1==t{print $2; exit}')
    [ -n "$cur" ] && pattern="$cur"
    if [ "$pattern" = "euclid" ]; then
      amc="m q snap s 0.95 env 12"
    else
      amc="m q pat $pattern snap s 0.95 env 12"
    fi
    seed=$(printf '%s' "$slug" | cksum | cut -d' ' -f1)
    amc="$amc seed $((seed % 9000 + 1000))"
    printf '%s\tGRIND\t%s\t%s\n' "$(jq -r --arg s "$slug" "select(.slug == \$s) | $INPUTS" "$MANIFEST")" "$pattern" "$amc"
  done < <(jq -r "$KEEP_SELECT | $FIELDS" "$MANIFEST")
  # Excluded rows: decided by the shell's jq select, no amc line.
  jq -r "$EXCL_SELECT | $INPUTS | . + \"\tEXCLUDED\t\t\"" "$MANIFEST"
} > "$OUT"
echo "wrote $OUT ($(wc -l < "$OUT") rows)"

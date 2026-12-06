#!/usr/bin/env bash
# sasha_vnov_c_grind.sh — BATCH 2: 25 MORE diverse grinds of "Саша - Вновь и вновь_Master.wav".
# Params: mesh-grind-params.py sasha-vnov-c 25 (fresh deterministic key, decorrelated from -b).
# Distinct basename prefix (Vnov2_XX) so grind-deliver's basename-keyed ledger ships these as NEW.
# Slices: 25 windows spread evenly over the 282s master — same shape as batch 1, own dir.
set -uo pipefail
cd "$(dirname "$0")/../.."
PY=.venv/bin/python
SRC="$HOME/.mesh/inbox/Саша - Вновь и вновь_Master.wav"
OUT=output/sasha-vnov-c
SLICES="$OUT/slices"
mkdir -p "$OUT" "$SLICES"
LOG="$OUT/grind.log"
DUR=282
SLEN=95
N=25

# label TAB amc tokens (c lo,hi stripped 2026-09-02; absent c => full-spectrum bypass)
PARAMS=(
'lib	m lib lib sim lk 6 l 472 ss 1.59 s 1.12 w 2 d 42 seed 96492'
'lib	m lib lib con lk 10 l 278 ss 0.7 s 0.81 w 4 sw 66 d 41 seed 10164'
'lib	m lib lib sim lk 4 l 528 ss 1.27 s 0.94 w 2 rv 0.15 d 45 seed 23469'
'lib	m lib lib con lk 6 l 149 ss 1.13 s 1.19 w 8 d 46 seed 86870'
'poly	m poly pr 5 l 158 ss 1.46 s 1.22 w 4 sw 50 d 40 seed 24714'
'poly	m poly pr 2;3 l 303 ss 0.88 s 1.25 w 4 sw 66 rv 0.3 d 57 seed 66947'
'poly	m poly pr 4;2 l 206 ss 0.89 s 0.8 w 2 rv 0.15 d 54 seed 61520'
'lib	m lib lib sim lk 10 l 396 ss 1.02 s 1.34 w 8 sw 33 rv 0.15 d 55 seed 56771'
'lib	m lib lib sim lk 10 l 491 ss 1.09 s 0.88 w 8 sw 66 d 49 seed 98230'
'lib	m lib lib sim lk 8 l 438 ss 1.01 s 0.93 w 8 sw 66 d 41 seed 25690'
'lib	m lib lib con lk 4 l 303 ss 0.8 s 1.12 w 4 d 51 seed 96298'
'q	m q pat aksak9 rot 6 l 491 ss 1.01 s 1.24 w 8 rv 0.3 d 55 seed 66831'
'q	m q pat bell6 rot 10 l 379 ss 1.27 s 1.26 w 2 sw 33 d 45 seed 86509'
'lib	m lib lib sim lk 10 l 439 ss 1.55 s 0.85 w 8 rv 0.3 d 48 seed 88324'
'lib	m lib lib sim lk 10 l 214 ss 1.02 s 0.87 w 2 sw 50 rv 0.15 d 46 seed 87416'
'lib	m lib lib con lk 8 l 267 ss 1.5 s 1.2 w 4 sw 50 d 57 seed 35560'
'q	m q pat rumba32 rot 10 l 329 ss 1.17 s 1.09 w 2 sw 33 d 42 seed 65662'
'lib	m lib lib con lk 10 l 164 ss 0.78 s 1.2 w 2 d 46 seed 93429'
'q	m q pat gnawa rot 3 l 416 ss 1.5 s 0.83 w 2 sw 66 rv 0.15 d 46 seed 57908'
'poly	m poly pr 5;4 l 379 ss 1.0 s 1.25 w 2 sw 66 rv 0.3 d 42 seed 52538'
'poly	m poly pr 4 l 274 ss 1.34 s 1.3 w 2 sw 33 rv 0.3 d 41 seed 55968'
'q	m q pat khandachapu rot 2 l 145 ss 0.66 s 0.82 w 8 rv 0.3 d 43 seed 961'
'poly	m poly pr 3 l 117 ss 1.06 s 0.83 w 8 d 53 seed 20931'
'lib	m lib lib sim lk 6 l 260 ss 0.59 s 1.25 w 4 sw 33 d 48 seed 62204'
'q	m q pat teental rot 3 l 298 ss 1.05 s 1.26 w 4 sw 50 d 44 seed 74161'
)

echo "=== sasha-vnov-c grind batch $(date -u +%FT%TZ) — $N renders ===" | tee -a "$LOG"

# 1) slices: start_i spread over the master, 95s each
for i in $(seq 0 $((N-1))); do
  s=$(( i * (DUR - SLEN) / (N - 1) ))
  sl="$SLICES/slice_$(printf %02d $i).wav"
  if [ ! -s "$sl" ]; then
    ffmpeg -v error -y -ss "$s" -t "$SLEN" -i "$SRC" "$sl" || { echo "SLICE-FAIL $i" | tee -a "$LOG"; continue; }
  fi
done
echo "slices: $(ls "$SLICES"/*.wav 2>/dev/null | wc -l)/$N" | tee -a "$LOG"

# 2) one render worker: slice -> grind (private scratch dir) -> verify -> (trim) -> Vnov2_XX
# Per-worker scratch dir: the parallel "newest mp3" heuristic raced under -P4 and
# cross-moved sibling renders (2026-09-02: renders 13/22 left unconsumed, Vnov2_22 mislabeled).
export PY SRC OUT SLICES LOG
worker() {
  local i="$1" margs="$2"
  local nn; nn=$(printf %02d "$i")
  local sl="$SLICES/slice_$nn.wav" final="$OUT/Vnov2_$nn.mp3"
  local scratch="$OUT/.scratch.$nn"
  [ -s "$sl" ] || { echo "SKIP $nn (no slice)"; return; }
  [ -s "$final" ] && { echo "DONE $nn (already)"; return; }
  mkdir -p "$scratch"
  local newest rc
  timeout 900 $PY main.py "$sl" "$scratch/" amc $margs >"$OUT/.$nn.render.log" 2>&1
  rc=$?
  [ $rc -ne 0 ] && { echo "RENDER-FAIL $nn rc=$rc" | tee -a "$LOG"; rm -rf "$scratch"; return; }
  newest=$(ls -t "$scratch"/*.mp3 2>/dev/null | head -1)
  if [ -z "$newest" ]; then
    echo "NO-OUTPUT $nn" | tee -a "$LOG"; rm -rf "$scratch"; return
  fi
  mv -f "$newest" "$final"; rm -rf "$scratch"
  # bloom check: a real granular grind is >1MB
  if [ "$(stat -c%s "$final")" -lt 1000000 ]; then
    echo "TINY $nn ($(stat -c%s "$final")B) — dropped" | tee -a "$LOG"; rm -f "$final"; return
  fi
  # verify vs its own slice; trim near-silent if asked, re-verify
  local tag verdict tv_out
  verdict=$(mesh-song-verify "$sl" "$final" 2>&1 | tail -1); rc=$?
  tag=SONG
  if [ $rc -eq 1 ] && printf %s "$verdict" | grep -q 'rework=trim-near-silent'; then
    local trimmed="${final%.mp3}.trim.mp3"
    if mesh-sound-reflex --trim "$final" "$trimmed" >/dev/null 2>&1; then
      tv_out=$(mesh-song-verify "$sl" "$trimmed" 2>&1 | tail -1)
      if [ $? -eq 0 ]; then mv -f "$trimmed" "$final"; verdict="$tv_out (trimmed)"; else rm -f "$trimmed"; tag=DROP; fi
    else tag=DROP; fi
  elif [ $rc -ne 0 ]; then tag=DROP; fi
  printf '%s\n' "amc $margs | verdict: $verdict" > "${final%.mp3}.txt"
  echo "$tag $nn $(du -h "$final" | cut -f1)  amc $margs" | tee -a "$LOG"
}
export -f worker

# 3) run, 4 in parallel
for i in $(seq 0 $((N-1))); do
  margs="${PARAMS[$i]#*$'\t'}"
  printf '%s\t%s\n' "$i" "$margs"
done | xargs -0 -d'\n' -P4 -I{} bash -c 'line="{}"; i="${line%%$'"'"'\t'"'"'*}"; m="${line#*$'"'"'\t'"'"'}"; worker "$i" "$m"'

echo "=== batch complete $(date -u +%FT%TZ): $(ls "$OUT"/Vnov2_*.mp3 2>/dev/null | wc -l)/$N shipped ===" | tee -a "$LOG"

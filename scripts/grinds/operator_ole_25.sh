#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/../.."

SRC="downloads/operator-mWEvjzbTLR4/John Coltrane   Olé.mp3"
RUN="output/operator-ole-25"
LOG="$RUN/batch.log"
mkdir -p "$RUN"

[ -s "$SRC" ] || { echo "SOURCE-MISSING $SRC" | tee -a "$LOG"; exit 1; }
echo "=== operator Ole 25-grind batch $(date -u +%FT%TZ) ===" | tee -a "$LOG"

for i in $(seq 1 25); do
  n=$(printf '%02d' "$i")
  echo "START $n $(date -u +%FT%TZ)" | tee -a "$LOG"
  tmp=$(mktemp)
  if timeout 1200 mesh-room-music --remix "$SRC" >"$tmp" 2>&1; then
    out=$(tail -n 1 "$tmp")
    if [ -s "$out" ]; then
      dest="$RUN/Ole_${n}.mp3"
      cp -p "$out" "$dest"
      if [ -s "$dest" ] && ffprobe -v error -select_streams a:0 -show_entries stream=codec_name -of csv=p=0 "$dest" >/dev/null 2>&1; then
        if mesh-room-music --deliver "$dest" "🎛 John Coltrane — Olé · grind $n/25" "Ole grind $n/25" "" "" >>"$LOG" 2>&1; then
          echo "SENT $n $(stat -c%s "$dest")B $dest" | tee -a "$LOG"
        else
          echo "DELIVERY-FAIL $n $dest" | tee -a "$LOG"
        fi
      else
        echo "INVALID $n $dest" | tee -a "$LOG"
      fi
    else
      echo "RENDER-FAIL $n $(tail -n 3 "$tmp" | tr '\n' ' ')" | tee -a "$LOG"
    fi
  else
    rc=$?
    echo "RENDER-FAIL $n rc=$rc $(tail -n 3 "$tmp" | tr '\n' ' ')" | tee -a "$LOG"
  fi
  rm -f "$tmp"
done

echo "=== complete $(date -u +%FT%TZ): $(find "$RUN" -maxdepth 1 -name 'Ole_*.mp3' | wc -l)/25 ===" | tee -a "$LOG"

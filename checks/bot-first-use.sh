#!/bin/sh
# Summarize recent, completed synthetic Telegram first-use sessions.
#
# Exit 0 GREEN, 2 RED (a current task is STUCK or stale evidence makes a reading UNKNOWN:
# 2 for a current STUCK task, 3 for missing/invalid/five-day-old evidence, as the duty declares).
set -u

TASKS="first-mix try-edit find-more"
MAX_AGE=432000

usage() {
  echo "usage: bot-first-use.sh --home PATH" >&2
}

home=
home_given=0
while [ $# -gt 0 ]; do
  case "$1" in
    --home)
      if [ $# -lt 2 ]; then usage; exit 2; fi
      home=$2
      home_given=1
      shift 2
      ;;
    --home=*)
      home=${1#--home=}
      home_given=1
      shift
      ;;
    -h|--help)
      echo "usage: bot-first-use.sh --home PATH"
      exit 0
      ;;
    *)
      usage
      echo "bot-first-use.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
  esac
done

if [ "$home_given" -ne 1 ]; then
  usage
  echo "bot-first-use.sh: error: the following arguments are required: --home" >&2
  exit 2
fi

now=$(date +%s 2>/dev/null) || {
  echo "cannot read the clock" >&2
  exit 3
}

# Read one chat.json and print "<finished_at><TAB><verdict>" for a valid finished
# receipt, nothing when the receipt has no verdict yet, or exit non-zero when the
# receipt is malformed (the Python producer raises ValueError for the whole task).
receipt() {
  jq -s -r '
    def pytruth:
      . != null and . != false and . != "" and . != [] and . != {} and . != 0;
    def pyint:
      if type == "number" then trunc
      elif type == "boolean" then (if . then 1 else 0 end)
      elif type == "string" and test("^[[:space:]]*[+-]?[0-9]+[[:space:]]*$") then
        (gsub("^[[:space:]]+|[[:space:]]+$"; "") | tonumber)
      else error("not an int") end;
    if length != 1 then error("not one JSON value")
    elif (.[0] | type) != "object" then error("not an object")
    elif (.[0] | has("verdict") | not) then empty
    else
      .[0] as $s |
      if ($s.verdict != "PASS" and $s.verdict != "STUCK") then error("verdict")
      elif ($s | has("finished_at") | not) then error("finished_at")
      elif ($s.finished_at | type) != "number" then error("finished_at")
      elif $s.finished_at != ($s.finished_at | floor) then error("finished_at")
      elif ($s.finding | pytruth | not) then error("finding")
      elif ($s.transcript | pytruth | not) then error("transcript")
      elif $s.verdict == "PASS" then
        (if ($s | has("renders") | not) then error("renders")
         else ($s.renders | pyint) as $r |
           if $r < 1 then error("renders")
           else "\($s.finished_at)\t\($s.verdict)" end
         end)
      else "\($s.finished_at)\t\($s.verdict)" end
    end
  ' "$1" 2>/dev/null
}

tab=$(printf '\t')
any_stuck=0
any_unknown=0
pairs=

for task in $TASKS; do
  dir=$home/bot-first-use/$task
  failed=0
  seen=0
  best_when=0
  best_verdict=UNKNOWN

  for path in "$dir"/*/chat.json "$dir"/.[!.]*/chat.json "$dir"/..?*/chat.json; do
    [ -e "$path" ] || [ -L "$path" ] || continue
    out=$(receipt "$path")
    rc=$?
    if [ "$rc" -ne 0 ]; then
      failed=1
      break
    fi
    [ -n "$out" ] || continue
    when=${out%%"$tab"*}
    verdict=${out#*"$tab"}
    case $when in
      -)
        failed=1
        break
        ;;
      -*)
        rest=${when#-}
        case $rest in
          ''|*[!0-9]*) failed=1; break ;;
        esac
        ;;
      *[!0-9]*)
        failed=1
        break
        ;;
    esac
    if [ "$seen" -eq 0 ] || [ "$when" -gt "$best_when" ] ||
       { [ "$when" -eq "$best_when" ] && [ "$verdict" = "STUCK" ]; }; then
      best_when=$when
      best_verdict=$verdict
      seen=1
    fi
  done

  if [ "$failed" -eq 1 ] || [ "$seen" -eq 0 ]; then
    when=0
    verdict=UNKNOWN
  else
    when=$best_when
    verdict=$best_verdict
  fi
  age=$((now - when))
  if [ "$age" -ge 0 ] && [ "$age" -le "$MAX_AGE" ]; then
    reading=$verdict
  else
    reading=UNKNOWN
  fi
  case $reading in
    STUCK) any_stuck=1 ;;
    UNKNOWN) any_unknown=1 ;;
  esac
  if [ -n "$pairs" ]; then
    pairs="$pairs, $task=$reading"
  else
    pairs="$task=$reading"
  fi
done

printf 'Bot first use: %s\n' "$pairs"
if [ "$any_stuck" -eq 1 ]; then
  exit 2
fi
if [ "$any_unknown" -eq 1 ]; then
  exit 3
fi
exit 0

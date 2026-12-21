#!/bin/sh
# Detector: the signal of signals — every registered signal has a live producer, a
# subscriber and a response (a signal without a listener is silent).
#
# Registry is generated: signals/registry.json (what the producer machinery itself
# registered: max_age, subscribers, registered_at per signal) plus the duties manifest
# for accounts coverage. One worst case per signal, judged only from bytes on disk:
# unmeasured, stale, unattended RED, ignored, unheard, failing producer unit, and self.
#
# Exit status:
#   0  GREEN (no causes)
#   2  RED (one or more causes, printed)
#   3  UNKNOWN: registry unreadable or malformed, so coverage cannot be judged
set -u

GREEN=0
RED=2
UNKNOWN=3
SELF_NAME=signal-coverage
RESPONSE_MULT=2
RESPONSE_MIN=1800
UNATTENDED_S=900
UNIT_PREFIX="mishe-producer-"
EVENT_MARK="signal-event: "
GATE_SKIP_MARK="unmet condition check"
NL='
'

prog=$(basename -- "$0" 2>/dev/null) || prog=signal-coverage.sh
usage() {
  if [ -n "$here" ]; then
    printf 'usage: %s [-h] [--home HOME] [--now NOW]\n' "$prog"
  else
    printf 'usage: %s [-h] --home HOME [--now NOW]\n' "$prog"
  fi
}
arg_error() {
  usage >&2
  printf '%s: error: %s\n' "$prog" "$1" >&2
  exit 2
}

# ---------------------------------------------------------------------------
# argument parsing (mirrors the Python argparse interface)
# ---------------------------------------------------------------------------
here=${MISHE_SEED_HOME:-${MISHE_TAUFTAUF_HOME:-}}
home=
now=
have_home=0
have_now=0
while [ $# -gt 0 ]; do
  case "$1" in
    --home)
      if [ $# -lt 2 ]; then
        arg_error "argument --home: expected one argument"
      fi
      home=$2
      have_home=1
      shift 2
      ;;
    --home=*)
      home=${1#--home=}
      have_home=1
      shift
      ;;
    --now)
      if [ $# -lt 2 ]; then
        arg_error "argument --now: expected one argument"
      fi
      now=$2
      have_now=1
      shift 2
      ;;
    --now=*)
      now=${1#--now=}
      have_now=1
      shift
      ;;
    -h|--help)
      usage
      printf '\n%s\n%s\n\n' "Detector: the signal of signals — every registered signal has a live producer," "a"
      printf 'options:\n  -h, --help   show this help message and exit\n  --home HOME  site home\n  --now NOW    test override for the epoch clock\n'
      exit 0
      ;;
    *)
      arg_error "unrecognized arguments: $1"
      ;;
  esac
done
if [ "$have_home" -eq 0 ]; then
  home=$here
fi
if [ "$have_home" -eq 0 ] && [ -z "$home" ]; then
  arg_error "the following arguments are required: --home"
fi
if [ "$have_now" -eq 1 ]; then
  if ! awk -v v="$now" 'BEGIN {
    exit !(v ~ /^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?$/)
  }'; then
    arg_error "argument --now: invalid float value: '$now'"
  fi
else
  now=$(date +%s.%N 2>/dev/null) || now=$(date +%s 2>/dev/null) || {
    printf 'signal-coverage: UNKNOWN\nsignal-coverage UNKNOWN: cannot read the clock\n'
    exit 3
  }
  case "$now" in
    *[!0-9.]*|.*|*.*.*) now=$(date +%s) ;;
  esac
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 3
repo=$(CDPATH= cd -- "$script_dir/.." && pwd -P) || exit 3

WD=$(mktemp -d "${TMPDIR:-/tmp}/gk-signal-coverage.XXXXXX") || {
  printf 'signal-coverage: UNKNOWN\nsignal-coverage UNKNOWN: cannot create temporary directory\n'
  exit 3
}
trap 'rm -rf "$WD"' EXIT HUP INT TERM

# ---------------------------------------------------------------------------
# small helpers
# ---------------------------------------------------------------------------
read_json() {
  # prints compact JSON for a readable single JSON value, else returns 1
  [ -f "$1" ] || return 1
  _out=$(jq -c . "$1" 2>/dev/null) || return 1
  [ -n "$_out" ] || return 1
  case "$_out" in *"$NL"*) return 1 ;; esac
  printf '%s' "$_out"
}

jget() {
  # compact JSON field of an object, null when absent or not an object
  printf '%s' "$1" | jq -c --arg k "$2" \
    'if type == "object" and has($k) then .[$k] else null end' 2>/dev/null || printf 'null'
}

is_py_num() {
  case "$1" in true|false) return 0 ;; esac
  printf '%s' "$1" | jq -e 'type == "number"' >/dev/null 2>&1
}

num_val() {
  case "$1" in
    true) printf '1' ;;
    false) printf '0' ;;
    *) printf '%s' "$1" ;;
  esac
}

num_gt() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a > b) }'; }
num_lt() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a < b) }'; }
num_ge() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a >= b) }'; }

fmt0() { awk -v x="$1" 'BEGIN { printf "%.0f", x }'; }
fmt1() { awk -v x="$1" 'BEGIN { printf "%.1f", x }'; }

py_fmt() {
  # Python str() of a JSON scalar (the values used in messages)
  case "$1" in
    ''|null) printf 'None' ;;
    true) printf 'True' ;;
    false) printf 'False' ;;
    \"*\") printf '%s' "$1" | jq -r . 2>/dev/null || printf '%s' "$1" ;;
    *) printf '%s' "$1" ;;
  esac
}

py_truthy() {
  printf '%s' "$1" | jq -e \
    '(. != null) and (. != false) and (. != "") and (. != 0) and (. != []) and (. != {})' \
    >/dev/null 2>&1
}

file_mtime() {
  # mtime as fractional epoch; fails when the path cannot be stat'ed
  [ -e "$1" ] || return 1
  _mt=$(find -L "$1" -maxdepth 0 -printf '%T@\n' 2>/dev/null) || return 1
  [ -n "$_mt" ] || return 1
  printf '%s' "$_mt"
}

add_cause() { printf '%s\036' "$1" >> "$WD/causes"; }
add_identity() { printf '%s\n' "$1" >> "$WD/identities"; }
add_note() { printf '%s\036' "$1" >> "$WD/notes"; }
add_detail() { printf '%s\036' "$1" >> "$WD/details"; }

registry_has() {
  printf '%s' "$1" | jq -e --arg k "$2" 'type == "object" and has($k)' >/dev/null 2>&1
}

# ---------------------------------------------------------------------------
# journal / systemctl evidence
# ---------------------------------------------------------------------------
gate_skips() {
  # $1 name, $2 since, $3 now -> count of gate-skip journal lines, or NONE
  _name=$1
  _s=$(awk -v v="$2" 'BEGIN { printf "%.0f", int(v) }')
  _u=$(awk -v v="$3" 'BEGIN { printf "%.0f", int(v) + 1 }')
  _outf="$WD/gate_skips.out"
  timeout 10 journalctl --user --no-pager -o cat --since "@$_s" --until "@$_u" \
    > "$_outf" 2>/dev/null
  _rc=$?
  if [ "$_rc" -ne 0 ]; then
    printf 'NONE'
    return 0
  fi
  _unit="${UNIT_PREFIX}${_name}."
  awk -v u="$_unit" -v m="$GATE_SKIP_MARK" \
    'BEGIN { n = 0 } { if (index($0, u) && index($0, m)) n++ } END { print n }' \
    "$_outf"
}

failing_units() {
  # writes failed unit names (one per line) to $WD/units and a note to $WD/unit_note
  : > "$WD/units"
  : > "$WD/unit_note"
  _bin=${MISHE_SYSTEMCTL_BIN-systemctl}
  _outf="$WD/units.out"
  if [ -z "$_bin" ]; then
    printf "%s" "unit state unmeasured: [Errno 2] No such file or directory: ''" \
      > "$WD/unit_note"
    return 0
  fi
  timeout 30 "$_bin" --user --failed --plain --no-legend --no-pager \
    > "$_outf" 2>/dev/null
  _rc=$?
  if [ "$_rc" -eq 0 ]; then
    awk '
      {
        line = $0
        sub(/^[[:space:]]+/, "", line)
        if (line ~ /^mishe-producer-/) {
          split(line, parts, /[[:space:]]+/)
          print parts[1]
        }
      }' "$_outf" > "$WD/units"
    return 0
  fi
  if [ "$_rc" -eq 124 ]; then
    printf "unit state unmeasured: Command '['%s', '--user', '--failed', '--plain', '--no-legend', '--no-pager']' timed out after 30 seconds" \
      "$_bin" > "$WD/unit_note"
    return 0
  fi
  if [ "$_rc" -eq 127 ]; then
    printf "unit state unmeasured: [Errno 2] No such file or directory: '%s'" \
      "$_bin" > "$WD/unit_note"
    return 0
  fi
  if [ "$_rc" -eq 126 ]; then
    printf "unit state unmeasured: [Errno 13] Permission denied: '%s'" \
      "$_bin" > "$WD/unit_note"
    return 0
  fi
  printf 'unit state unmeasured: systemctl exit %s' "$_rc" > "$WD/unit_note"
}

# ---------------------------------------------------------------------------
# dispositions store (matching mishe_tauftauf.dispositions active/listing)
# ---------------------------------------------------------------------------
disp_valid_key() {
  _k=$1
  [ -n "$_k" ] || return 1
  [ "${#_k}" -le 128 ] || return 1
  case "$_k" in
    [._:-]*) return 1 ;;
    *[!A-Za-z0-9._:-]*) return 1 ;;
  esac
  return 0
}

disp_path() {
  # $1 home, $2 key
  disp_valid_key "$2" || return 1
  _enc=$(printf '%s' "$2" | tr ':' '_')
  printf '%s/dispositions/%s.json' "$1" "$_enc"
}

disp_well_formed() {
  printf '%s' "$1" | jq -e '
    type == "object"
    and (.kind == "benign" or .kind == "known" or .kind == "parked")
    and (.key | type == "string" and length > 0)
    and (.owner | type == "string" and (gsub("[ \t\r\n]"; "") | length) > 0)
    and (.evidence | type == "string" and (gsub("[ \t\r\n]"; "") | length) > 0)
    and (.created | type == "number")
    and (.recheck_at | type == "number")
    and (if has("coverage") then (.coverage == null or .coverage == "verdict") else true end)
    and (if .kind == "parked" then
           ((.role | type == "string" and length > 0) and (.key == ("parked:" + .role)))
         else (has("role") | not) end)
  ' >/dev/null 2>&1
}

disp_active() {
  # $1 home, $2 key, $3 now -> prints JSON record when active
  _file=$(disp_path "$1" "$2") || return 1
  _rec=$(read_json "$_file") || return 1
  disp_well_formed "$_rec" || return 1
  printf '%s' "$_rec" | jq -e --arg k "$2" '.key == $k' >/dev/null 2>&1 || return 1
  _recheck=$(num_val "$(jget "$_rec" recheck_at)")
  num_lt "$3" "$_recheck" || return 1
  printf '%s' "$_rec"
}

disp_listing() {
  # $1 home, $2 now -> one JSON record per line, UNREADABLE for bad files;
  # returns 2 when the store cannot be listed.
  _root="$1/dispositions"
  if [ ! -e "$_root" ]; then
    return 0
  fi
  if [ ! -d "$_root" ]; then
    return 0
  fi
  if [ ! -r "$_root" ] || [ ! -x "$_root" ]; then
    return 2
  fi
  _files=$(find "$_root" -mindepth 1 -maxdepth 1 -name '*.json' -printf '%f\n' 2>/dev/null) || return 2
  printf '%s\n' "$_files" > "$WD/disp_files"
  LC_ALL=C sort "$WD/disp_files" > "$WD/disp_files.sorted"
  while IFS= read -r _f; do
    [ -n "$_f" ] || continue
    _rec=$(read_json "$_root/$_f") || { printf 'UNREADABLE\n'; continue; }
    if ! disp_well_formed "$_rec"; then
      printf 'UNREADABLE\n'
      continue
    fi
    _key=$(printf '%s' "$_rec" | jq -r '.key' 2>/dev/null)
    _enc=$(printf '%s' "$_key" | tr ':' '_')
    if [ "${_enc}.json" != "$_f" ]; then
      printf 'UNREADABLE\n'
      continue
    fi
    _recheck=$(num_val "$(jget "$_rec" recheck_at)")
    if num_ge "$2" "$_recheck"; then _exp=true; else _exp=false; fi
    printf '%s' "$_rec" | jq -c --argjson e "$_exp" '. + {expired: $e}'
  done < "$WD/disp_files.sorted"
}

dispositioned() {
  # $1 home, $3 name, $4 now, $5 observed_at (empty for none) -> prints answer
  _rec=$(disp_active "$1" "$3" "$4") || _rec=
  if [ -n "$_rec" ]; then
    if [ -z "$5" ]; then
      printf '%s' "$_rec"
      return 0
    fi
    _created=$(num_val "$(jget "$_rec" created)")
    if num_ge "$_created" "$5"; then
      printf '%s' "$_rec"
      return 0
    fi
  fi
  _rec=$(disp_active "$1" "parked:$3" "$4") || _rec=
  if [ -n "$_rec" ]; then
    _kind=$(printf '%s' "$_rec" | jq -r '.kind' 2>/dev/null)
    if [ "$_kind" = "parked" ]; then
      printf '%s' "$_rec"
      return 0
    fi
  fi
  return 1
}

inactive_known() {
  # $1 home, $2 name, $3 now, $4 observed_at -> prints first matching known record
  _rows=$(disp_listing "$1" "$3") || return 1
  printf '%s\n' "$_rows" > "$WD/inactive_rows"
  while IFS= read -r _row; do
    [ -n "$_row" ] || continue
    [ "$_row" = "UNREADABLE" ] && continue
    _key=$(printf '%s' "$_row" | jq -r '.key' 2>/dev/null)
    [ "$_key" = "$2" ] || continue
    _kind=$(printf '%s' "$_row" | jq -r '.kind' 2>/dev/null)
    [ "$_kind" = "known" ] || continue
    _exp=$(printf '%s' "$_row" | jq -r '.expired' 2>/dev/null)
    _created=$(num_val "$(jget "$_row" created)")
    if [ "$_exp" = "true" ] || num_lt "$_created" "$4"; then
      printf '%s' "$_row"
      return 0
    fi
  done < "$WD/inactive_rows"
  return 1
}

recheck_servable() {
  printf '%s' "$1" | jq -e '
    type == "object" and has("reoffer") and
    (if has("subscribers") then
       (.subscribers |
        if type == "array" then any(.[]; (type == "string" and length > 0))
        elif type == "string" then length > 0
        else false end)
     else false end)
  ' >/dev/null 2>&1
}

expired_healthy_dispositions() {
  # $1 home, $2 sigdir, $3 registry json, $4 now
  # prints: NONE<TAB><TAB>1  or  count<TAB>space-joined-names<TAB>unreadable
  _root="$1/dispositions"
  if [ ! -d "$_root" ]; then
    printf 'NONE||1\n'
    return 0
  fi
  _rows=$(disp_listing "$1" "$4") || {
    printf 'NONE||1\n'
    return 0
  }
  : > "$WD/eh_names"
  _unreadable=0
  printf '%s\n' "$_rows" > "$WD/eh_rows"
  while IFS= read -r _row; do
    [ -n "$_row" ] || continue
    if [ "$_row" = "UNREADABLE" ]; then
      _unreadable=$((_unreadable + 1))
      continue
    fi
    _kind=$(printf '%s' "$_row" | jq -r '.kind' 2>/dev/null)
    [ "$_kind" = "known" ] || continue
    _exp=$(printf '%s' "$_row" | jq -r '.expired' 2>/dev/null)
    [ "$_exp" = "true" ] || continue
    _name=$(printf '%s' "$_row" | jq -r '.key' 2>/dev/null)
    [ -n "$_name" ] || continue
    registry_has "$3" "$_name" || continue
    _entry=$(printf '%s' "$3" | jq -c --arg k "$_name" '.[$k]')
    _max_raw=$(jget "$_entry" max_age)
    is_py_num "$_max_raw" || continue
    _max=$(num_val "$_max_raw")
    num_gt "$_max" 0 || continue
    _seen=$(file_mtime "$2/$_name.seen") || continue
    awk -v n="$4" -v s="$_seen" -v m="$_max" 'BEGIN { exit !((n - s) > m) }' && continue
    _reading=$(read_json "$2/$_name.json") || continue
    _is_obj=$(printf '%s' "$_reading" | jq -r 'type == "object"' 2>/dev/null)
    [ "$_is_obj" = "true" ] || continue
    _val=$(printf '%s' "$_reading" | jq -r \
      'if has("value") and (.value == "GREEN" or .value == "VERIFIED") then "yes" else "no" end' 2>/dev/null)
    [ "$_val" = "yes" ] || continue
    printf '%s\n' "$_name" >> "$WD/eh_names"
  done < "$WD/eh_rows"
  LC_ALL=C sort "$WD/eh_names" > "$WD/eh_names.sorted"
  _count=$(wc -l < "$WD/eh_names.sorted" | tr -d ' ')
  _names=$(awk 'BEGIN { n=0 } { if (n) printf " "; printf "%s", $0; n++ }' "$WD/eh_names.sorted")
  printf '%s|%s|%s\n' "$_count" "$_names" "$_unreadable"
}

# ---------------------------------------------------------------------------
# wake attendance
# ---------------------------------------------------------------------------
wake_attended() {
  # globals: WAKES_DIR, WAKE_TURN, OWNERS_NL -> prints yes/no/unknown
  _wdir=$WAKES_DIR
  _turn=$WAKE_TURN
  if [ ! -d "$_wdir" ]; then
    printf 'unknown'
    return 0
  fi
  _entries=$(find "$_wdir" -mindepth 1 -maxdepth 1 -printf '%f\t%T@\n' 2>/dev/null)
  if [ $? -ne 0 ]; then
    printf 'unknown'
    return 0
  fi
  if [ -z "$OWNERS_NL" ]; then
    printf 'no'
    return 0
  fi
  printf '%s\n' "$_entries" > "$WD/wake_entries"
  printf '%s\n' "$OWNERS_NL" > "$WD/wake_owners"
  awk -F '\t' -v turn="$_turn" '
    FNR == NR { owners[$0] = 1; next }
    {
      mt[$1] = $2
      if ($1 ~ /^wake-.*\.prompt\.md$/) prompts[++np] = $1
    }
    END {
      for (i = 1; i <= np; i++) {
        name = prompts[i]
        len = length(name) - 15
        if (len <= 0) continue
        stem = substr(name, 6, len)
        p = 0
        for (j = length(stem); j >= 1; j--) {
          if (substr(stem, j, 1) == "-") { p = j; break }
        }
        if (p == 0) continue
        role = substr(stem, 1, p - 1)
        digits = substr(stem, p + 1)
        if (!(role in owners)) continue
        if (digits !~ /^[0-9]+$/) continue
        base = "wake-" stem
        end = ""
        if ((base ".yield.json") in mt) end = mt[base ".yield.json"]
        else if ((base ".prompt.out.jsonl") in mt) end = mt[base ".prompt.out.jsonl"]
        else if ((base ".prompt.out.json") in mt) end = mt[base ".prompt.out.json"]
        if (end == "") {
          s = digits + 0
          if (s > 4e10) s /= 1e9
          end = s
        }
        if (end + 0 >= turn + 0) { print "yes"; exit 0 }
      }
      print "no"
    }
  ' "$WD/wake_owners" "$WD/wake_entries"
}

# ---------------------------------------------------------------------------
# accounts coverage / provider forecasts
# ---------------------------------------------------------------------------
accounts_unmeasured() {
  # $1 home, $2 repo -> prints a note line (empty when no note)
  _budget=$(read_json "$1/engine/budget.json") || _budget=
  if [ -d "$2/duties.json" ]; then
    printf "duties.json unreadable: [Errno 21] Is a directory: '%s/duties.json'" "$2"
    return 0
  fi
  if [ ! -f "$2/duties.json" ]; then
    printf "duties.json unreadable: [Errno 2] No such file or directory: '%s/duties.json'" "$2"
    return 0
  fi
  if [ ! -r "$2/duties.json" ]; then
    printf "duties.json unreadable: [Errno 13] Permission denied: '%s/duties.json'" "$2"
    return 0
  fi
  _text=$(cat "$2/duties.json" 2>/dev/null) || {
    printf "duties.json unreadable: [Errno 13] Permission denied: '%s/duties.json'" "$2"
    return 0
  }
  if [ -n "$_budget" ] && printf '%s' "$_budget" | \
      jq -e 'type == "object" and (.accounts | type == "object")' >/dev/null 2>&1; then
    return 0
  fi
  printf 'engine/budget.json unmeasured (owner: budget duties)'
}

dark_provider_verdicts() {
  # $1 home, $2 registry json, $3 now -> writes causes/identities, prints dark note
  _path="$1/operator/autonomy-repair-20261106/provider-budget-latest.json"
  _record=$(read_json "$_path") || {
    printf '%s' "provider verdicts unmeasured (publisher record absent or unreadable)"
    return 0
  }
  _mtime=$(file_mtime "$_path") || {
    printf '%s' "provider verdicts unmeasured (publisher record absent or unreadable)"
    return 0
  }
  _age=$(awk -v n="$3" -v m="$_mtime" 'BEGIN { printf "%.17g", n - m }')
  if awk -v a="$_age" 'BEGIN { exit !(a > 3600) }'; then
    _hours=$(fmt1 "$(awk -v a="$_age" 'BEGIN { printf "%.17g", a / 3600 }')")
    printf 'provider verdicts unmeasured (publisher record %s h old)' "$_hours"
    return 0
  fi
  if ! printf '%s' "$_record" | jq -e 'type == "object" and (.accounts | type == "object")' >/dev/null 2>&1; then
    printf '%s' "provider verdicts unmeasured (publisher record has no accounts)"
    return 0
  fi
  printf '%s' "$_record" | jq -r '.accounts | keys[]' > "$WD/accounts"
  : > "$WD/dark_summary"
  while IFS= read -r _account; do
    [ -n "$_account" ] || continue
    _result=$(printf '%s' "$_record" | jq -c --arg k "$_account" '.accounts[$k]')
    case "$_account" in
      claude) _name=budget-claude ;;
      codex-a) _name=budget-codex ;;
      *) _name="budget-$_account" ;;
    esac
    if printf '%s' "$_result" | jq -e 'type == "object"' >/dev/null 2>&1; then
      _state_raw=$(jget "$_result" state)
    else
      _state_raw=null
    fi
    _state=$(py_fmt "$_state_raw")
    if registry_has "$2" "$_name"; then
      if [ "$_account" = codex-a ]; then
        _signal_note="publisher includes burn forecasts, ${_name} checks spent windows"
      else
        _signal_note="signal ${_name}"
      fi
      printf '%s=%s (%s)\036' "$_account" "$_state" "$_signal_note" >> "$WD/dark_summary"
      continue
    fi
    printf '%s=%s (NO signal %s)\036' "$_account" "$_state" "$_name" >> "$WD/dark_summary"
    if [ "$_state_raw" = '"RED"' ]; then
      if printf '%s' "$_result" | jq -e 'type == "object" and has("reason")' >/dev/null 2>&1; then
        _reason_raw=$(jget "$_result" reason)
      elif printf '%s' "$_result" | jq -e 'type == "object"' >/dev/null 2>&1; then
        _reason_raw=null
      else
        _reason_raw='""'
      fi
      _reason=$(py_fmt "$_reason_raw")
      _cause="dark-provider-verdict: ${_account} RED — ${_reason}; no registered signal ${_name} to wake a subscriber"
      if _answer=$(dispositioned "$1" "$repo" "$_name" "$3" ""); then
        _akind=$(printf '%s' "$_answer" | jq -r '.kind')
        _aowner=$(printf '%s' "$_answer" | jq -r '.owner')
        _arecheck=$(num_val "$(jget "$_answer" recheck_at)")
        _due=$(date -u -d "@$_arecheck" '+%d %b %H:%MZ')
        _cause="${_cause}; dispositioned ${_akind} by ${_aowner} until ${_due} — RED is intended visibility"
      else
        _cause="${_cause} (register it with a reoffer and an owner, or disposition the known forecast)"
      fi
      add_cause "$_cause"
      add_identity "dark-provider:${_account}"
    fi
  done < "$WD/accounts"
  _summary=$(awk 'BEGIN { RS = "\036"; n = 0 } { if (n) printf "; "; printf "%s", $0; n++ }' "$WD/dark_summary")
  printf 'provider-verdicts: %s' "$_summary"
}

# ---------------------------------------------------------------------------
# main run
# ---------------------------------------------------------------------------
sigdir="$home/signals"
: > "$WD/causes"
: > "$WD/identities"
: > "$WD/notes"
: > "$WD/details"

if ! registry=$(read_json "$sigdir/registry.json"); then
  _cause="signals/registry.json unreadable: coverage cannot be judged"
  printf 'signal-coverage: UNKNOWN\n%s\n' "$_cause"
  exit 3
fi
if ! printf '%s' "$registry" | jq -e 'type == "object" and length > 0' >/dev/null 2>&1; then
  _cause="signals/registry.json unreadable: coverage cannot be judged"
  printf 'signal-coverage: UNKNOWN\n%s\n' "$_cause"
  exit 3
fi
_malformed=$(printf '%s' "$registry" | jq -r \
  '[to_entries[] | select(.value | type != "object") | .key] | sort | join(", ")')
if [ -n "$_malformed" ]; then
  _cause="signals/registry.json entries are not objects: ${_malformed}; coverage cannot judge them"
  printf 'signal-coverage: UNKNOWN\n%s\n' "$_cause"
  exit 3
fi

n_registered=$(printf '%s' "$registry" | jq 'length')
n_ok=0
n_unmeasured=0
n_stale=0
n_ignored=0
n_unattended=0
n_unheard=0
n_unserveable=0
n_dark=0
n_expired_healthy=
expired_healthy_set=0

printf '%s' "$registry" | jq -r 'keys[]' > "$WD/names"

while IFS= read -r name; do
  [ -n "$name" ] || continue
  entry=$(printf '%s' "$registry" | jq -c --arg k "$name" '.[$k]')
  max_raw=$(jget "$entry" max_age)
  if ! is_py_num "$max_raw"; then
    add_note "${name}: registry entry without max_age"
    continue
  fi
  max_age=$(num_val "$max_raw")
  if ! num_gt "$max_age" 0; then
    add_note "${name}: registry entry without max_age"
    continue
  fi
  reading=
  if _r=$(read_json "$sigdir/$name.json"); then
    if [ "$_r" != "null" ]; then reading=$_r; fi
  fi
  seen=$(file_mtime "$sigdir/$name.seen") || seen=
  if [ -z "$reading" ] && [ -z "$seen" ]; then
    reg_raw=$(jget "$entry" registered_at)
    if is_py_num "$reg_raw"; then
      reg_at=$(num_val "$reg_raw")
      if awk -v n="$now" -v r="$reg_at" -v m="$max_age" \
          'BEGIN { exit !(n > r + m) }'; then
        n_unmeasured=$((n_unmeasured + 1))
        _hours=$(fmt1 "$(awk -v n="$now" -v r="$reg_at" 'BEGIN { printf "%.17g", (n - r) / 3600 }')")
        add_cause "unmeasured: ${name} registered but never observed (${_hours} h since registration)"
        add_identity "unmeasured:${name}"
      else
        add_note "${name}: never observed, inside grace"
      fi
    else
      add_note "${name}: never observed, inside grace"
    fi
    continue
  fi

  ran=$(file_mtime "$sigdir/$name.ran") || ran=
  beat=
  if [ -n "$seen" ] && [ -n "$ran" ]; then
    if num_ge "$seen" "$ran"; then beat=$seen; else beat=$ran; fi
  elif [ -n "$seen" ]; then
    beat=$seen
  elif [ -n "$ran" ]; then
    beat=$ran
  fi
  if [ -n "$beat" ] && awk -v n="$now" -v b="$beat" -v m="$max_age" \
      'BEGIN { exit !((n - b) > m) }'; then
    n_stale=$((n_stale + 1))
    skips=$(gate_skips "$name" "$beat" "$now")
    if [ "$skips" = "NONE" ]; then
      why="producer missed cadence (journal unreadable, skips unknown)"
    elif [ "${skips:-0}" -gt 0 ] 2>/dev/null; then
      why="${skips} run(s) skipped by the containment condition in that gap (a trip, not a dead producer; RED until the next run)"
    else
      why="producer missed cadence"
    fi
    _age_min=$(fmt0 "$(awk -v n="$now" -v b="$beat" 'BEGIN { printf "%.17g", (n - b) / 60 }')")
    _max_min=$(fmt0 "$(awk -v m="$max_age" 'BEGIN { printf "%.17g", m / 60 }')")
    add_cause "stale: ${name} freshness stamp ${_age_min} min old (max_age ${_max_min} min) — ${why}"
    add_identity "stale:${name}"
    continue
  fi

  if [ "$name" = "$SELF_NAME" ]; then
    n_ok=$((n_ok + 1))
    continue
  fi

  if [ -n "$reading" ]; then
    val_raw=$(jget "$reading" value)
    state_raw=$(jget "$reading" state)
    obs_raw=$(jget "$reading" observed_at)
  else
    val_raw=null
    state_raw=null
    obs_raw=null
  fi
  _alert=0
  case "$val_raw" in
    '"RED"'|'"UNKNOWN"') _alert=1 ;;
  esac
  if [ "$state_raw" != "null" ] && [ "$state_raw" != '"OK"' ]; then
    _alert=1
  fi
  if [ "$_alert" -eq 1 ] && is_py_num "$obs_raw"; then
    obs_at=$(num_val "$obs_raw")
    bound=$(awk -v m="$max_age" \
      'BEGIN { b = 2 * m; if (1800 > b) b = 1800; printf "%.17g", b }')
    if [ "$val_raw" = '"RED"' ] && awk -v n="$now" -v o="$obs_at" \
        'BEGIN { exit !((n - o) > 900) }'; then
      # owners: subscribers filtered to strings, preserving order
      OWNERS_NL=$(printf '%s' "$entry" | jq -r \
        'if type == "object" and has("subscribers") and (.subscribers | type == "array")
         then .subscribers[] | select(type == "string") else empty end')
      WAKES_DIR="$home/wakes"
      WAKE_TURN="$obs_at"
      attended=$(wake_attended)
      if [ "$attended" = "unknown" ]; then
        add_note "${name}: wake evidence unmeasured, attendance unknown"
      elif [ "$attended" = "no" ]; then
        n_unattended=$((n_unattended + 1))
        if [ -n "$OWNERS_NL" ]; then
          named=$(printf '%s\n' "$OWNERS_NL" | awk 'BEGIN { n = 0 } { if (n) printf ", "; printf "%s", $0; n++ }')
        else
          named="health"
        fi
        _age_min=$(fmt0 "$(awk -v n="$now" -v o="$obs_at" 'BEGIN { printf "%.17g", (n - o) / 60 }')")
        add_cause "unattended-red: ${name} RED ${_age_min} min with no wake of owner ${named} since it turned — wake ${named} now"
        add_identity "unattended-red:${name}"
        continue
      fi
    fi
    if awk -v n="$now" -v o="$obs_at" -v b="$bound" \
        'BEGIN { exit !((n - o) > b) }'; then
      if answer=$(dispositioned "$home" "$repo" "$name" "$now" "$obs_at"); then
        if py_truthy "$val_raw"; then _vs=$(py_fmt "$val_raw"); else _vs=$(py_fmt "$state_raw"); fi
        _akind=$(printf '%s' "$answer" | jq -r '.kind')
        _aowner=$(printf '%s' "$answer" | jq -r '.owner')
        add_note "${name}: ${_vs} dispositioned ${_akind} by ${_aowner}"
        if [ "$_akind" = "known" ] && ! recheck_servable "$entry"; then
          n_unserveable=$((n_unserveable + 1))
          _recheck=$(num_val "$(jget "$answer" recheck_at)")
          _recheck_fmt=$(fmt0 "$_recheck")
          add_cause "unserveable-disposition: ${name} known disposition by ${_aowner} has recheck_at ${_recheck_fmt} but no recheck wake — registration needs a reoffer and a subscriber (yielding.py:220)"
          add_identity "unserveable:${name}:${_aowner}"
        fi
        continue
      fi
      n_ignored=$((n_ignored + 1))
      if py_truthy "$val_raw"; then _vs=$(py_fmt "$val_raw"); else _vs=$(py_fmt "$state_raw"); fi
      _age_h=$(fmt1 "$(awk -v n="$now" -v o="$obs_at" 'BEGIN { printf "%.17g", (n - o) / 3600 }')")
      _bound_h=$(fmt1 "$(awk -v b="$bound" 'BEGIN { printf "%.17g", b / 3600 }')")
      cause="ignored: ${name} reading ${_vs} unchanged ${_age_h} h > bound ${_bound_h} h"
      identity="ignored:${name}"
      if inactive=$(inactive_known "$home" "$name" "$now" "$obs_at"); then
        in_recheck_raw=$(jget "$inactive" recheck_at)
        if is_py_num "$in_recheck_raw"; then
          in_recheck=$(num_val "$in_recheck_raw")
          in_owner=$(printf '%s' "$inactive" | jq -r '.owner')
          in_exp=$(printf '%s' "$inactive" | jq -r '.expired')
          if [ "$in_exp" = "true" ]; then
            _due=$(date -u -d "@$in_recheck" '+%H:%M:%SZ')
            cause="${cause}; known disposition by ${in_owner} lapsed ${_due} — recheck that resolver"
            _recheck_fmt=$(fmt0 "$in_recheck")
            identity="${identity}:lapsed:${in_owner}:${_recheck_fmt}"
            if [ -n "$in_owner" ]; then
              OWNERS_NL="$in_owner"
              WAKES_DIR="$home/wakes"
              WAKE_TURN="$in_recheck"
              if [ "$(wake_attended)" = "yes" ]; then
                cause="${cause}; resolver ${in_owner} wake seen since the lapse"
              fi
            fi
          else
            cause="${cause}; known disposition by ${in_owner} predates the current reading — recheck that resolver"
            in_created=$(num_val "$(jget "$inactive" created)")
            _created_fmt=$(fmt0 "$in_created")
            identity="${identity}:predates:${in_owner}:${_created_fmt}"
          fi
        fi
      fi
      add_cause "$cause"
      add_identity "$identity"
      continue
    fi
    if py_truthy "$val_raw"; then _vs=$(py_fmt "$val_raw"); else _vs=$(py_fmt "$state_raw"); fi
    add_note "${name}: ${_vs} fresh, response pending"
    continue
  fi
  n_ok=$((n_ok + 1))
done < "$WD/names"

# ---------------------------------------------------------------------------
# orphan signal files on disk
# ---------------------------------------------------------------------------
find "$sigdir" -mindepth 1 -maxdepth 1 -name '*.json' -printf '%f\n' 2>/dev/null \
  > "$WD/on_disk.raw"
: > "$WD/on_disk"
while IFS= read -r _f; do
  [ -n "$_f" ] || continue
  case "$_f" in
    registry.json|*.memory.json|*-cursors.json) continue ;;
  esac
  printf '%s\n' "${_f%.json}" >> "$WD/on_disk"
done < "$WD/on_disk.raw"
LC_ALL=C sort -u "$WD/on_disk" > "$WD/on_disk.sorted"
LC_ALL=C sort -u "$WD/names" > "$WD/names.sorted"
LC_ALL=C comm -23 "$WD/on_disk.sorted" "$WD/names.sorted" > "$WD/orphans"
n_unheard=$(wc -l < "$WD/orphans" | tr -d ' ')
if [ "$n_unheard" -gt 0 ]; then
  _listed=$(awk 'NR <= 12 { if (NR > 1) printf ", "; printf "%s", $0 }' "$WD/orphans")
  if [ "$n_unheard" -gt 12 ]; then
    _listed="${_listed} …"
  fi
  add_detail "unheard (no subscriber): ${_listed}"
fi

# ---------------------------------------------------------------------------
# failing producer units
# ---------------------------------------------------------------------------
failing_units
if [ -s "$WD/unit_note" ]; then
  add_note "$(cat "$WD/unit_note")"
elif [ -s "$WD/units" ]; then
  _unit_list=$(awk 'BEGIN { n = 0 } { if (n) printf ", "; printf "%s", $0; n++ }' "$WD/units")
  add_cause "failing-producer units: ${_unit_list}"
  _unit_sorted=$(LC_ALL=C sort "$WD/units" | awk 'BEGIN { n = 0 } { if (n) printf ","; printf "%s", $0; n++ }')
  add_identity "failing-units:${_unit_sorted}"
fi

# ---------------------------------------------------------------------------
# self freshness
# ---------------------------------------------------------------------------
self_entry=$(printf '%s' "$registry" | jq -c --arg k "$SELF_NAME" \
  'if has($k) then .[$k] else null end')
if printf '%s' "$self_entry" | jq -e 'type == "object"' >/dev/null 2>&1; then
  self_seen=$(file_mtime "$sigdir/$SELF_NAME.seen") || self_seen=
  if [ -n "$self_seen" ]; then
    self_max_raw=$(jget "$self_entry" max_age)
    if [ "$self_max_raw" = "null" ]; then self_max_raw=0; fi
    if is_py_num "$self_max_raw"; then
      self_max=$(num_val "$self_max_raw")
      if awk -v n="$now" -v s="$self_seen" -v m="$self_max" \
          'BEGIN { exit !((n - s) > m) }'; then
        _age_min=$(fmt0 "$(awk -v n="$now" -v s="$self_seen" 'BEGIN { printf "%.17g", (n - s) / 60 }')")
        add_cause "self stale: signal-coverage stamp ${_age_min} min old — this producer missed its cadence"
        add_identity "self-stale"
      fi
    fi
  fi
fi

# ---------------------------------------------------------------------------
# budget accounts coverage note
# ---------------------------------------------------------------------------
_account_note=$(accounts_unmeasured "$home" "$repo")
if [ -n "$_account_note" ]; then
  add_note "$_account_note"
fi

# ---------------------------------------------------------------------------
# budget-window-care detail and dark provider verdicts
# ---------------------------------------------------------------------------
: > "$WD/budget_case"
for probe in budget-opencode-go budget-claude budget-codex; do
  entry=$(printf '%s' "$registry" | jq -c --arg k "$probe" \
    'if has($k) then .[$k] else null end')
  if ! printf '%s' "$entry" | jq -e 'type == "object"' >/dev/null 2>&1; then
    continue
  fi
  _probe_reading=$(read_json "$sigdir/$probe.json") || _probe_reading='{}'
  if ! printf '%s' "$_probe_reading" | jq -e 'type == "object"' >/dev/null 2>&1; then
    _probe_reading='{}'
  fi
  _val_raw=$(printf '%s' "$_probe_reading" | jq -c \
    'if has("value") then .value else "unmeasured" end')
  _val=$(py_fmt "$_val_raw")
  _subs=$(printf '%s' "$entry" | jq -r \
    'if has("subscribers") and (.subscribers | type == "array")
     then (.subscribers | map(if type == "string" then . else "" end) | join(","))
     else "" end')
  [ -n "$_subs" ] || _subs=none
  _max=$(num_val "$(jget "$entry" max_age)")
  _max_min=$(fmt0 "$(awk -v m="$_max" 'BEGIN { printf "%.17g", m / 60 }')")
  printf '%s=%s (subs %s, max_age %sm)\036' "$probe" "$_val" "$_subs" "$_max_min" \
    >> "$WD/budget_case"
done
_budget_line=$(awk 'BEGIN { RS = "\036"; n = 0 } { if (n) printf "; "; printf "%s", $0; n++ }' "$WD/budget_case")
[ -n "$_budget_line" ] || _budget_line="no budget signal registered"
add_detail "budget-window-care: ${_budget_line}"

_dark_note=$(dark_provider_verdicts "$home" "$registry" "$now")
# dark_provider_verdicts appended causes directly; count identities with dark-provider prefix
n_dark=$(awk '/^dark-provider:/ { n++ } END { printf "%d", n + 0 }' "$WD/identities")
add_detail "$_dark_note"
case "$_dark_note" in
  'provider verdicts unmeasured'*) add_note "$_dark_note" ;;
esac

# ---------------------------------------------------------------------------
# expired dispositions on healthy signals
# ---------------------------------------------------------------------------
_exp_result=$(expired_healthy_dispositions "$home" "$sigdir" "$registry" "$now")
IFS='|' read -r _exp_count _exp_names _exp_unreadable <<EOF
$_exp_result
EOF
if [ "$_exp_count" != "NONE" ]; then
  expired_healthy_set=1
  n_expired_healthy=$_exp_count
  _names_part=
  if [ -n "$_exp_names" ]; then
    _names_part=$(printf '%s' "$_exp_names" | awk '{
      n = split($0, a, " ")
      m = (n > 8) ? 8 : n
      printf " ("
      for (i = 1; i <= m; i++) { if (i > 1) printf ", "; printf "%s", a[i] }
      printf ")"
    }')
  fi
  add_detail "expired-known-on-healthy-signal: ${_exp_count}${_names_part}"
fi
if [ "${_exp_unreadable:-0}" -gt 0 ]; then
  add_note "UNKNOWN disposition hygiene metric: ${_exp_unreadable} unreadable record(s)"
fi

# ---------------------------------------------------------------------------
# verdict and output
# ---------------------------------------------------------------------------
if [ -s "$WD/causes" ]; then
  verdict=RED
  code=$RED
else
  verdict=GREEN
  code=$GREEN
fi

event=
if [ "$verdict" = "RED" ]; then
  _ident_joined=$(LC_ALL=C sort -u "$WD/identities")
  event=$(printf '%s' "$_ident_joined" | sha256sum | awk '{ print substr($1, 1, 16) }')
fi

# detail block
: > "$WD/detail"
if [ "$n_registered" -gt 0 ]; then printf 'registered: %s\n' "$n_registered" >> "$WD/detail"; fi
if [ "$n_ok" -gt 0 ]; then printf 'ok: %s\n' "$n_ok" >> "$WD/detail"; fi
if [ "$n_unmeasured" -gt 0 ]; then printf 'unmeasured: %s\n' "$n_unmeasured" >> "$WD/detail"; fi
if [ "$n_stale" -gt 0 ]; then printf 'stale: %s\n' "$n_stale" >> "$WD/detail"; fi
if [ "$n_ignored" -gt 0 ]; then printf 'ignored: %s\n' "$n_ignored" >> "$WD/detail"; fi
if [ "$n_unattended" -gt 0 ]; then printf 'unattended: %s\n' "$n_unattended" >> "$WD/detail"; fi
if [ "$n_unheard" -gt 0 ]; then printf 'unheard: %s\n' "$n_unheard" >> "$WD/detail"; fi
if [ "$n_unserveable" -gt 0 ]; then printf 'unserveable: %s\n' "$n_unserveable" >> "$WD/detail"; fi
if [ "$n_dark" -gt 0 ]; then printf 'dark_providers: %s\n' "$n_dark" >> "$WD/detail"; fi
if [ "$expired_healthy_set" -eq 1 ] && [ "${n_expired_healthy:-0}" -gt 0 ]; then
  printf 'expired_healthy_dispositions: %s\n' "$n_expired_healthy" >> "$WD/detail"
fi
if [ -s "$WD/units" ]; then
  while IFS= read -r _u; do
    [ -n "$_u" ] || continue
    printf 'unit %s failed\n' "$_u" >> "$WD/detail"
  done < "$WD/units"
fi
if [ -s "$WD/details" ]; then
  awk 'BEGIN { RS = "\036" } { printf "%s\n", $0 }' "$WD/details" >> "$WD/detail"
fi
if [ -s "$WD/notes" ]; then
  awk 'BEGIN { RS = "\036" } NR <= 6 { printf "%s\n", $0 }' "$WD/notes" >> "$WD/detail"
fi
if [ -n "$event" ]; then
  printf '%s%s\n' "$EVENT_MARK" "$event" >> "$WD/detail"
fi

if [ -s "$WD/causes" ]; then
  _first=$(awk 'BEGIN { RS = "\036" } NR == 1 { printf "%s", $0 }' "$WD/causes")
  printf 'signal-coverage: %s: %s\n' "$verdict" "$_first"
  awk 'BEGIN { RS = "\036" } NR > 1 { printf "  cause: %s\n", $0 }' "$WD/causes"
else
  printf 'signal-coverage: %s\n' "$verdict"
fi
cat "$WD/detail"
exit "$code"

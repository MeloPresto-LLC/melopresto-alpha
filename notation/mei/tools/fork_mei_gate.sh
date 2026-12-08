#!/bin/bash
# External gate over MeloPresto Score's MEI export. Run it before merging any
# melopresto-score pull request and merge only on PASS (owner decision 3a,
# 2026-11-11, replacing the 03:00 scheduled run of 2026-09-14, which failed
# unseen for weeks). Pass the pull request's built binary in MELO_GATE_MSCORE.
#
# Without MELO_GATE_MSCORE the script
# builds the fork's current melo/main in its own gate worktree (never the primary
# checkout), then runs tools/musescore_gate.py against that binary: every
# fixture work goes MusicXML -> Score -> MEI (path 2) and direct MEI -> Score
# -> .mscz -> MEI (path 3), each export is validated with tools/validate_mei.py
# (RelaxNG, the official MEI 5.1 Schematron layer, the profile Schematron,
# exact checks) and compared semantically. Output lands under
# reports/generated/fork-gate/<date>/ with LAST_STATUS beside it.
#
# Environment overrides: MELO_GATE_MSCORE (skip the build, gate this binary),
# MELO_GATE_SKIP_BUILD=1 (reuse the gate worktree's last build),
# MELO_QT_BIN (default ~/Qt/6.10.2/macos/bin), MELO_ROOT.
set -u
MELO_ROOT="${MELO_ROOT:-$(cd "$(dirname "$0")/../../.." && pwd)}"
MEI_MELO="$(cd "$(dirname "$0")/.." && pwd)"
FORK="$MELO_ROOT/GitHub/melopresto-score"
GATE_WT="$MELO_ROOT/Temp/fork-mei-gate"
PYTHON="${PYTHON:-$MELO_ROOT/.venv/bin/python}"
QT_BIN="${MELO_QT_BIN:-$HOME/Qt/6.10.2/macos/bin}"
STAMP="$(date +%Y-%m-%d)"
OUT="$MEI_MELO/reports/generated/fork-gate/$STAMP"
STATUS="$MEI_MELO/reports/generated/fork-gate/LAST_STATUS"
mkdir -p "$OUT"
LOG="$OUT/gate.log"
exec > >(tee -a "$LOG") 2>&1
echo "== fork MEI gate $(date '+%Y-%m-%d %H:%M:%S %z')"

finish() {
  echo "$STAMP $1 ${2:-}" > "$STATUS"
  echo "== $1 ${2:-}"
  [ "$1" = "PASS" ]
}

MSCORE="${MELO_GATE_MSCORE:-}"
if [ -z "$MSCORE" ]; then
  # 1. gate worktree on the fork's current melo/main, detached (never the primary checkout)
  if [ ! -d "$GATE_WT" ]; then
    git -C "$FORK" fetch -q origin || finish FAIL "fetch" || exit 1
    git -C "$FORK" worktree add -q --detach "$GATE_WT" origin/melo/main || finish FAIL "worktree add" || exit 1
  else
    git -C "$GATE_WT" fetch -q origin || finish FAIL "fetch" || exit 1
    git -C "$GATE_WT" checkout -q --detach origin/melo/main || finish FAIL "checkout" || exit 1
  fi
  echo "fork commit: $(git -C "$GATE_WT" log --oneline -1)"
  # 2. build (incremental after the first night; the build dir lives inside the worktree)
  if [ "${MELO_GATE_SKIP_BUILD:-0}" != "1" ]; then
    ( cd "$GATE_WT" && PATH="$QT_BIN:$PATH" CMAKE_PREFIX_PATH="$(dirname "$QT_BIN")" \
        MUSESCORE_BUILD_UNIT_TESTS=OFF MUSESCORE_BUILD_VST_MODULE=ON \
        bash ninja_build.sh -t release ) || finish FAIL "build" || exit 1
  fi
  MSCORE="$GATE_WT/build.release/src/app/mscore.app/Contents/MacOS/mscore"
fi
[ -x "$MSCORE" ] || { finish FAIL "no binary at $MSCORE"; exit 1; }
echo "binary: $MSCORE"

# 3. schemas from source, then the gate (validation + semantic parity on both paths)
( cd "$MEI_MELO" && make -s schemas PYTHON="$PYTHON" ) || finish FAIL "schemas" || exit 1
if QT_QPA_PLATFORM=offscreen "$PYTHON" "$MEI_MELO/tools/musescore_gate.py" --mscore "$MSCORE" --out "$OUT"; then
  finish PASS "manifest $OUT/musescore-gate-manifest.json"
else
  finish FAIL "see $OUT/musescore-gate-manifest.json"
fi

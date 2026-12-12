#!/usr/bin/env bash
set -euo pipefail

BIN="${1:-./target/release/imprint}"
if [[ ! -x "$BIN" ]]; then
  echo "Error: binary not executable: $BIN" >&2
  exit 1
fi

TMPDIR="$(mktemp -d)"
SPOOL_COLOR="$TMPDIR/spool-color"
SPOOL_MONO="$TMPDIR/spool-mono"
mkdir -p "$SPOOL_COLOR" "$SPOOL_MONO"

PID_COLOR=""
PID_MONO=""

cleanup() {
  for pid in "$PID_COLOR" "$PID_MONO"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$TMPDIR"
}
trap cleanup EXIT

ippeveprinter -n localhost -p 18631 -d "$SPOOL_COLOR" -k -2 -s 20,10 \
  -M Imprint -m "Mock Color ET-3850" \
  -f image/pwg-raster,image/urf,image/jpeg \
  "Imprint Mock Color" >"$TMPDIR/color.log" 2>&1 &
PID_COLOR="$!"

ippeveprinter -n localhost -p 18632 -d "$SPOOL_MONO" -k -s 20 \
  -M Imprint -m "Mock Mono URF" \
  -f image/urf \
  "Imprint Mock Mono" >"$TMPDIR/mono.log" 2>&1 &
PID_MONO="$!"

wait_for_printer() {
  local uri="$1"
  for _ in $(seq 1 50); do
    if "$BIN" --probe "$uri" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.1
  done
  echo "Timed out waiting for mock printer at $uri" >&2
  cat "$TMPDIR/color.log" "$TMPDIR/mono.log" >&2 || true
  return 1
}

wait_for_printer "ipp://127.0.0.1:18631/ipp/print"
wait_for_printer "ipp://127.0.0.1:18632/ipp/print"

echo "[1/6] Probing color PWG+URF mock printer..."
OUT_PROBE_COLOR="$("$BIN" --probe ipp://127.0.0.1:18631/ipp/print)"
echo "$OUT_PROBE_COLOR"
grep -q "Mock Color ET-3850" <<<"$OUT_PROBE_COLOR"
grep -q "Test Print  : image/pwg-raster" <<<"$OUT_PROBE_COLOR"

echo "[2/6] Running dry-run test print + PNG export..."
PNG_OUT="$TMPDIR/mock-color.png"
OUT_DRY="$("$BIN" --test-print ipp://127.0.0.1:18631/ipp/print --dry-run --save-png "$PNG_OUT")"
echo "$OUT_DRY"
grep -q "Dry-run OK" <<<"$OUT_DRY"
[[ -s "$PNG_OUT" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    assert f.read(8) == b"\x89PNG\r\n\x1a\n", "Invalid PNG header"
' "$PNG_OUT"
[[ "$(find "$SPOOL_COLOR" -type f | wc -l)" -eq 0 ]]

echo "[3/6] Verifying IMPRINT_DRY_RUN=1 safety guard..."
OUT_ENV_DRY="$(IMPRINT_DRY_RUN=1 "$BIN" --test-print ipp://127.0.0.1:18631/ipp/print)"
echo "$OUT_ENV_DRY"
grep -q "Dry-run OK" <<<"$OUT_ENV_DRY"
[[ "$(find "$SPOOL_COLOR" -type f | wc -l)" -eq 0 ]]

echo "[4/6] Submitting real IPP PWG Raster job to mock color printer..."
OUT_PRINT_COLOR="$("$BIN" --test-print ipp://127.0.0.1:18631/ipp/print)"
echo "$OUT_PRINT_COLOR"
grep -q "Submitted job #1" <<<"$OUT_PRINT_COLOR"
SPOOL_FILE_COLOR="$(find "$SPOOL_COLOR" -type f | head -n 1)"
[[ -n "$SPOOL_FILE_COLOR" && -s "$SPOOL_FILE_COLOR" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    assert f.read(4) == b"RaS2", "Expected RaS2 PWG Raster spool file"
' "$SPOOL_FILE_COLOR"

echo "[5/6] Probing mono URF-only mock printer..."
OUT_PROBE_MONO="$("$BIN" --probe ipp://127.0.0.1:18632/ipp/print)"
echo "$OUT_PROBE_MONO"
grep -q "Mock Mono URF" <<<"$OUT_PROBE_MONO"
grep -q "Test Print  : image/urf" <<<"$OUT_PROBE_MONO"

echo "[6/6] Submitting real IPP Apple Raster (URF) job to mock mono printer..."
OUT_PRINT_MONO="$("$BIN" --test-print ipp://127.0.0.1:18632/ipp/print)"
echo "$OUT_PRINT_MONO"
grep -q "Submitted job #1" <<<"$OUT_PRINT_MONO"
SPOOL_FILE_MONO="$(find "$SPOOL_MONO" -type f | head -n 1)"
[[ -n "$SPOOL_FILE_MONO" && -s "$SPOOL_FILE_MONO" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    assert f.read(8) == b"UNIRAST\x00", "Expected UNIRAST Apple Raster spool file"
' "$SPOOL_FILE_MONO"

echo "All 6 mock IPP integration checks passed!"

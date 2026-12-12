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
SPOOL_PDF_COLOR="$TMPDIR/spool-pdf-color"
SPOOL_PDF_MONO="$TMPDIR/spool-pdf-mono"
mkdir -p "$SPOOL_COLOR" "$SPOOL_MONO" "$SPOOL_PDF_COLOR" "$SPOOL_PDF_MONO"

PID_COLOR=""
PID_MONO=""
PID_PDF_COLOR=""
PID_PDF_MONO=""

cleanup() {
  for pid in "$PID_COLOR" "$PID_MONO" "$PID_PDF_COLOR" "$PID_PDF_MONO"; do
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
  cat "$TMPDIR/color.log" "$TMPDIR/mono.log" "$TMPDIR/pdf-color.log" "$TMPDIR/pdf-mono.log" >&2 || true
  return 1
}

wait_for_printer "ipp://127.0.0.1:18631/ipp/print"
wait_for_printer "ipp://127.0.0.1:18632/ipp/print"

echo "[1/11] Probing color PWG+URF mock printer..."
OUT_PROBE_COLOR="$("$BIN" --probe ipp://127.0.0.1:18631/ipp/print)"
echo "$OUT_PROBE_COLOR"
grep -q "Mock Color ET-3850" <<<"$OUT_PROBE_COLOR"
grep -q "Test Print  : image/pwg-raster" <<<"$OUT_PROBE_COLOR"

echo "[2/11] Running dry-run test print + PNG export..."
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

echo "[3/11] Verifying IMPRINT_DRY_RUN=1 safety guard..."
OUT_ENV_DRY="$(IMPRINT_DRY_RUN=1 "$BIN" --test-print ipp://127.0.0.1:18631/ipp/print)"
echo "$OUT_ENV_DRY"
grep -q "Dry-run OK" <<<"$OUT_ENV_DRY"
[[ "$(find "$SPOOL_COLOR" -type f | wc -l)" -eq 0 ]]

echo "[4/11] Submitting real IPP PWG Raster job to mock color printer..."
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

echo "[5/11] Probing mono URF-only mock printer..."
OUT_PROBE_MONO="$("$BIN" --probe ipp://127.0.0.1:18632/ipp/print)"
echo "$OUT_PROBE_MONO"
grep -q "Mock Mono URF" <<<"$OUT_PROBE_MONO"
grep -q "Test Print  : image/urf" <<<"$OUT_PROBE_MONO"

echo "[6/11] Submitting real IPP Apple Raster (URF) job to mock mono printer..."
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

SAMPLE_PDF="$TMPDIR/sample-3p.pdf"
python3 - "$SAMPLE_PDF" <<'PY'
import sys

def make_3page_pdf(out_path):
    objs = []
    # 1: Catalog, 2: Pages, 3: Font
    objs.append(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n")
    objs.append(b"2 0 obj\n<< /Type /Pages /Kids [4 0 R 6 0 R 8 0 R] /Count 3 >>\nendobj\n")
    objs.append(b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n")
    for idx, (page_id, cont_id) in enumerate([(4, 5), (6, 7), (8, 9)], start=1):
        objs.append(
            f"{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            f"/Resources << /Font << /F1 3 0 R >> >> /Contents {cont_id} 0 R >>\nendobj\n".encode()
        )
        stream = (
            f"0.15 0.45 0.85 rg 50 680 495 90 re f "
            f"0.05 0.05 0.05 rg BT /F1 24 Tf 65 620 Td (Imprint PDF Mock Page {idx}) Tj ET\n"
        ).encode()
        objs.append(
            f"{cont_id} 0 obj\n<< /Length {len(stream)} >>\nstream\n".encode()
            + stream
            + b"endstream\nendobj\n"
        )

    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = [0]
    for obj in objs:
        offsets.append(len(out))
        out.extend(obj)
    xref_pos = len(out)
    out.extend(f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode())
    for off in offsets[1:]:
        out.extend(f"{off:010d} 00000 n \n".encode())
    out.extend(
        f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n".encode()
    )
    with open(out_path, "wb") as f:
        f.write(out)

make_3page_pdf(sys.argv[1])
PY

ippeveprinter -n localhost -p 18633 -d "$SPOOL_PDF_COLOR" -k -2 -s 20,10 \
  -M Imprint -m "Mock PDF Color ET-3850" \
  -f image/pwg-raster,image/urf,image/jpeg \
  "Imprint Mock PDF Color" >"$TMPDIR/pdf-color.log" 2>&1 &
PID_PDF_COLOR="$!"

ippeveprinter -n localhost -p 18634 -d "$SPOOL_PDF_MONO" -k -s 20 \
  -M Imprint -m "Mock PDF Mono URF" \
  -f image/urf \
  "Imprint Mock PDF Mono" >"$TMPDIR/pdf-mono.log" 2>&1 &
PID_PDF_MONO="$!"

wait_for_printer "ipp://127.0.0.1:18633/ipp/print"
wait_for_printer "ipp://127.0.0.1:18634/ipp/print"

echo "[7/11] Running --print-pdf dry-run with options + PNG preview export..."
PDF_PNG_OUT="$TMPDIR/pdf-preview.png"
OUT_PDF_DRY="$("$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$SAMPLE_PDF" \
  --pages 1-2 --color monochrome --dpi 300 --orientation portrait --scaling fit \
  --dry-run --save-preview-png "$PDF_PNG_OUT")"
echo "$OUT_PDF_DRY"
grep -q "2 selected page(s), 2 total sheet(s)" <<<"$OUT_PDF_DRY"
grep -q "Dry-run OK" <<<"$OUT_PDF_DRY"
[[ -s "$PDF_PNG_OUT" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    assert f.read(8) == b"\x89PNG\r\n\x1a\n", "Invalid PDF preview PNG header"
' "$PDF_PNG_OUT"
[[ "$(find "$SPOOL_PDF_COLOR" -type f | wc -l)" -eq 0 ]]

echo "[8/11] Verifying IMPRINT_DRY_RUN=1 safety guard for --print-pdf..."
OUT_PDF_ENV="$(IMPRINT_DRY_RUN=1 "$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$SAMPLE_PDF" --pages 1)"
echo "$OUT_PDF_ENV"
grep -q "Dry-run OK" <<<"$OUT_PDF_ENV"
[[ "$(find "$SPOOL_PDF_COLOR" -type f | wc -l)" -eq 0 ]]

echo "[9/11] Submitting real multi-page PWG Raster PDF job to mock color printer..."
OUT_PDF_COLOR="$("$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$SAMPLE_PDF" \
  --pages 1-2 --dpi 300 --quality high --orientation portrait)"
echo "$OUT_PDF_COLOR"
grep -q "Submitted job #1" <<<"$OUT_PDF_COLOR"
SPOOL_FILE_PDF_COLOR="$(find "$SPOOL_PDF_COLOR" -type f | sort | tail -n 1)"
[[ -n "$SPOOL_FILE_PDF_COLOR" && -s "$SPOOL_FILE_PDF_COLOR" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    assert f.read(4) == b"RaS2", "Expected RaS2 PWG Raster spool file for PDF"
' "$SPOOL_FILE_PDF_COLOR"

echo "[10/11] Submitting real multi-page Apple Raster (URF) PDF job to mock mono printer..."
OUT_PDF_MONO="$("$BIN" --print-pdf ipp://127.0.0.1:18634/ipp/print "$SAMPLE_PDF" \
  --pages 1,3 --color monochrome)"
echo "$OUT_PDF_MONO"
grep -q "Submitted job #1" <<<"$OUT_PDF_MONO"
SPOOL_FILE_PDF_MONO="$(find "$SPOOL_PDF_MONO" -type f | sort | tail -n 1)"
[[ -n "$SPOOL_FILE_PDF_MONO" && -s "$SPOOL_FILE_PDF_MONO" ]]
python3 -c '
import sys
with open(sys.argv[1], "rb") as f:
    hdr = f.read(12)
    assert hdr[:8] == b"UNIRAST\x00", "Expected UNIRAST Apple Raster spool file for PDF"
    assert hdr[8:12] == b"\x00\x00\x00\x02", f"Expected 2 pages in URF header, got {hdr[8:12]!r}"
' "$SPOOL_FILE_PDF_MONO"

echo "[11/11] Verifying password-protected PDF unlocking (--password & IMPRINT_PDF_PASSWORD)..."
ENC_PDF="$TMPDIR/encrypted.pdf"
python3 - "$ENC_PDF" <<'PY'
import hashlib, struct, sys

PADDING = bytes([
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41,
    0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80,
    0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
])

def rc4(key, data):
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) & 0xFF
        s[i], s[j] = s[j], s[i]
    i = j = 0
    out = bytearray()
    for b in data:
        i = (i + 1) & 0xFF
        j = (j + s[i]) & 0xFF
        s[i], s[j] = s[j], s[i]
        out.append(b ^ s[(s[i] + s[j]) & 0xFF])
    return bytes(out)

def pad_pw(pw):
    b = pw.encode("latin1")[:32]
    return b + PADDING[:32 - len(b)]

def make_encrypted_pdf(out_path, user_pw="imprint-secret", owner_pw="imprint-owner"):
    p_val = -4
    id0 = bytes(range(0x10, 0x20))
    o_key = hashlib.md5(pad_pw(owner_pw)).digest()[:5]
    o_val = rc4(o_key, pad_pw(user_pw))
    key_in = pad_pw(user_pw) + o_val + struct.pack("<i", p_val) + id0
    file_key = hashlib.md5(key_in).digest()[:5]
    u_val = rc4(file_key, PADDING)

    plain_stream = b"0.15 0.45 0.85 rg 40 660 200 120 re f 0.05 0.05 0.05 rg BT /F1 24 Tf 50 600 Td (Encrypted OK) Tj ET\n"
    obj_key = hashlib.md5(file_key + b"\x05\x00\x00\x00\x00").digest()[:10]
    enc_stream = rc4(obj_key, plain_stream)

    objs = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        b"2 0 obj\n<< /Type /Pages /Kids [4 0 R] /Count 1 >>\nendobj\n",
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n",
        b"4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>\nendobj\n",
        f"5 0 obj\n<< /Length {len(enc_stream)} >>\nstream\n".encode() + enc_stream + b"\nendstream\nendobj\n",
        f"6 0 obj\n<< /Filter /Standard /V 1 /R 2 /P {p_val} /O <{o_val.hex()}> /U <{u_val.hex()}> >>\nendobj\n".encode(),
    ]
    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = [0]
    for obj in objs:
        offsets.append(len(out))
        out.extend(obj)
    xref_pos = len(out)
    out.extend(f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode())
    for off in offsets[1:]:
        out.extend(f"{off:010d} 00000 n \n".encode())
    out.extend(
        f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R /Encrypt 6 0 R /ID [<{id0.hex()}> <{id0.hex()}>] >>\nstartxref\n{xref_pos}\n%%EOF\n".encode()
    )
    with open(out_path, "wb") as f:
        f.write(out)

make_encrypted_pdf(sys.argv[1])
PY

if "$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$ENC_PDF" --dry-run >/dev/null 2>&1; then
  echo "Expected encrypted PDF without password to fail" >&2
  exit 1
fi
if "$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$ENC_PDF" --password wrong-pw --dry-run >/dev/null 2>&1; then
  echo "Expected encrypted PDF with wrong password to fail" >&2
  exit 1
fi
OUT_ENC_ARG="$("$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$ENC_PDF" --password imprint-secret --dry-run)"
echo "$OUT_ENC_ARG"
grep -q "Dry-run OK" <<<"$OUT_ENC_ARG"

OUT_ENC_ENV="$(IMPRINT_PDF_PASSWORD=imprint-secret "$BIN" --print-pdf ipp://127.0.0.1:18633/ipp/print "$ENC_PDF" --dry-run)"
echo "$OUT_ENC_ENV"
grep -q "Dry-run OK" <<<"$OUT_ENC_ENV"

echo "All 11 mock IPP integration checks passed!"

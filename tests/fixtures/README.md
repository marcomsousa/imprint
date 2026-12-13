# Test fixtures

Tiny hand-built PDFs used by `tests/mock_ipp.rs`:

- `sample-3p.pdf` — plain 3-page A4 document ("Imprint PDF Mock Page N").
- `encrypted.pdf` — 1-page PDF (RC4 40-bit, revision 2) protected with the user
  password `imprint-secret` (owner password `imprint-owner`).

Both contain only synthetic text and are safe to publish.

## Summary
<!-- Briefly describe what this PR changes and why. -->

## Type of Change
- [ ] Bug fix (`fix:`)
- [ ] New feature (`feat:`)
- [ ] Translation / i18n (`feat(i18n):` / `fix(i18n):`)
- [ ] Documentation (`docs:`)
- [ ] CI / build / maintenance (`chore:` / `ci:`)

## Verification
<!-- List the checks you ran (with IMPRINT_DRY_RUN=1 or mock ippeveprinter where applicable). -->
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test --verbose` (includes `tests/mock_ipp.rs` when `ippeveprinter` is available)
- [ ] `cargo test --release --test mock_ipp --verbose` (if printing/IPP/PDF code changed)
- [ ] `desktop-file-validate` & `appstreamcli validate --pedantic` (if `data/` files changed)

## Checklist
- [ ] Branch is up to date with `main` and contains only changes relevant to this PR.
- [ ] No physical print jobs or private local network IPs/secrets were committed or hard-coded.
- [ ] If `Cargo.lock` changed, `python3 build-aux/gen-cargo-sources.py` was run and `build-aux/cargo-sources.json` is updated.
- [ ] If UI text changed, `po/imprint.pot` and all `po/*.po` catalogs are updated and pass `cargo test i18n::tests`.
- [ ] `CHANGELOG.md` was left untouched (updated only in dedicated release PRs).

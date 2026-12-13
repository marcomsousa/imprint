# Contributing to Imprint

Thank you for your interest in contributing to **Imprint**!  
Imprint is a native GTK 4 / Libadwaita Linux desktop app for direct, driverless IPP/IPPS printer discovery and printing built on Rust, `OpenPrinting/libcups` 3.0, and `poppler-glib`.

## Quick Start

### Option A — Build & Test with Flatpak (Recommended)

You will need `flatpak`, `flatpak-builder`, and the `org.gnome.Sdk//51` + `org.freedesktop.Sdk.Extension.rust-stable//26.08` runtimes from Flathub:

```bash
flatpak install flathub org.gnome.Platform//51 org.gnome.Sdk//51 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08

flatpak run org.flatpak.Builder --user --install --force-clean builddir \
  io.github.marcomsousa.Imprint.yml

flatpak run io.github.marcomsousa.Imprint
```

### Option B — Native Linux Build (Fedora / Workstation)

Install Rust (`cargo`, `clippy`), GTK 4, Libadwaita, Poppler-GLib, GNU gettext, Avahi, and `libcups` 3.0 (`3.0.5` with Avahi + GnuTLS). If your distribution only ships CUPS 2.x, see [`.github/workflows/ci.yml`](.github/workflows/ci.yml) for how `libcups 3.0.5` is built into `/opt/libcups-3.0.5`.

```bash
cargo clippy --all-targets -- -D warnings
cargo test --verbose
cargo build --release
```

## Testing Guidelines

1. **Always avoid real physical print jobs during automated tests:** set `IMPRINT_DRY_RUN=1` (or pass `--dry-run` in CLI commands) unless explicitly testing a physical printer you own.
2. **Run linter, unit tests, and mock IPP integration tests:**
   ```bash
   cargo clippy --all-targets -- -D warnings
   cargo test --verbose
   ```
   When `ippeveprinter` (from `libcups 3.0`) and a running `avahi-daemon` / system D-Bus are available, `tests/mock_ipp.rs` automatically runs as part of `cargo test` (or standalone with `cargo test --test mock_ipp --verbose`). It spawns ephemeral local `ippeveprinter` instances on free `localhost` ports and verifies probe, dry-run guards, PWG Raster, Apple Raster (URF), multi-page PDF printing, and encrypted PDF unlocking. You can also test the optimized release binary via `cargo test --release --test mock_ipp --verbose`.
3. **Validate metadata** when touching `.desktop` or AppStream files:
   ```bash
   desktop-file-validate data/io.github.marcomsousa.Imprint.desktop
   appstreamcli validate --pedantic --explain data/io.github.marcomsousa.Imprint.metainfo.xml
   ```

## Creating a Pull Request

The `main` branch is protected and requires all CI checks (`Build, Unit Tests, Clippy & Mock IPP` on `x86_64` and `aarch64`, plus `Verify Version, Changelog & Cargo Sources`) to pass before merging.

1. **Create a focused branch** from up-to-date `main`:
   - Features: `feat/<short-topic>`
   - Bug fixes: `fix/<short-topic>`
   - Documentation: `docs/<short-topic>`
   - Maintenance: `chore/<short-topic>`
2. **Keep PRs small and single-purpose.** Avoid bundling unrelated refactors with feature work.
3. **Use [Conventional Commits](https://www.conventionalcommits.org/)** for commit messages and PR titles (e.g., `feat(pdf): ...`, `fix(cups): ...`, `docs: ...`).
4. **Do not edit `CHANGELOG.md` in regular PRs.** `CHANGELOG.md` is updated only in dedicated release PRs (`chore/release-vX.Y.Z`) so parallel PRs never collide.
5. **If you modify `Cargo.toml` / `Cargo.lock`:** regenerate the offline Flatpak Cargo vendor manifest before committing:
   ```bash
   python3 build-aux/gen-cargo-sources.py
   ```
6. **If you add or change user-facing UI strings:** wrap them with `crate::i18n::{tr, ntr, tr_fmt, ntr_fmt}`, add them to [`po/imprint.pot`](po/imprint.pot), and update every catalog listed in [`po/LINGUAS`](po/LINGUAS) (`es`, `pt`, `fr`, `de`). Validate with:
   ```bash
   cargo test i18n::tests
   ```
7. **Open the Pull Request** against `main` and fill out the checklist in [`.github/pull_request_template.md`](.github/pull_request_template.md). Never commit build outputs (`target/`, `builddir/`, `repo/`, `.flatpak-builder/`).

## Adding or Updating Translations

Imprint uses standard GNU `gettext` under `po/`:
- [`po/LINGUAS`](po/LINGUAS): newline-separated list of active locale codes.
- [`po/imprint.pot`](po/imprint.pot): template of all translatable `msgid` / `msgid_plural` strings.
- `po/<lang>.po`: UTF-8 catalog for each language in `po/LINGUAS`.

Every `.po` catalog is validated with `msgfmt --check --strict` during builds and verified by `i18n::tests::test_po_catalogs_complete_and_placeholders_match` (no fuzzy/empty entries and exact `{placeholder}` parity).

## Release Process (Maintainers)

1. Open a dedicated `chore/release-vX.Y.Z` PR against `main` bumping the version in `Cargo.toml`, `Cargo.lock`, `data/io.github.marcomsousa.Imprint.metainfo.xml`, `po/*.{pot,po}`, and promoting release notes into `CHANGELOG.md`.
2. Merge the release PR once all CI checks pass.
3. Tag `vX.Y.Z` on `main` (`git tag -a vX.Y.Z -m "Release vX.Y.Z" && git push origin vX.Y.Z`) to trigger [`.github/workflows/release.yml`](.github/workflows/release.yml), which publishes the GitHub Release (`imprint.flatpakref`) and updates the GPG-signed Flatpak OSTree repository on GitHub Pages.

## Flathub & Generative AI Policy Notice

Per Flathub submission requirements, upstream AI-assisted contributions must be disclosed if present, and any future submission manifest/PR on `flathub/flathub` must be authored and reviewed directly by a human maintainer.

## License

Contributions are licensed under [`GPL-3.0-or-later`](LICENSE).

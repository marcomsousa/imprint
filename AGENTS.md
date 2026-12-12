# Imprint — Project & Agent Guidelines

**Application ID:** `io.github.marcomsousa.Imprint`  
**Repository:** `https://github.com/marcomsousa/imprint`  
**License:** `GPL-3.0-or-later`

This file documents Imprint’s architecture, build and test commands, technical invariants, and repository rules for contributors and automated coding agents. For human contributor onboarding and Pull Request conventions, also see [CONTRIBUTING.md](CONTRIBUTING.md).

## Project Overview

**Imprint** is a native Linux desktop application for direct, driverless IPP/IPPS network printer discovery and printing built with:
- **UI:** Rust (`gtk4` 0.11 + `libadwaita` 0.9) targeting `org.gnome.Platform//51` (GNOME 51 / GTK 4.24 / Libadwaita 1.10).
- **IPP & DNS-SD Engine:** `OpenPrinting/libcups` `3.0` (`3.0.5` in the bundled Flatpak/CI environment) accessed through a thin, thread-safe C shim (`csrc/cups3_shim.c`) linked via `pkg-config` (`cups3`).
- **PDF Rendering Engine:** `poppler-glib` (`poppler 26.12.0` + `poppler-data 0.4.12` in Flatpak) accessed via `csrc/pdf_shim.c`, supporting password-protected PDFs, live print preview, and streaming directly as `application/pdf` or rasterized PWG Raster / Apple Raster (`image/urf`).
- **Architecture Principle:** Communicate directly with IPP/IPPS printers without legacy PPD files or depending on a host CUPS 2.x daemon, exposing full printer capabilities (600 dpi PWG Raster / URF, `auto` / `auto-monochrome` color modes, ink/toner levels, duplex, and media options).

## Repository Layout

- `src/main.rs`: Application entry point, GTK/Adwaita startup (`HANDLES_OPEN`), application-level keyboard shortcuts, and headless CLI modes (`--discover-cli`, `--probe <target>`, `--test-print <target>`, `--print-pdf <target> <file.pdf>`).
- `src/cups.rs`: Safe Rust wrappers over `csrc/cups3_shim.h`, URI normalization, raster/PDF capability negotiation, marker helpers, UI/CLI label formatters, and unit tests.
- `src/pdf.rs`: Safe Rust wrappers over `csrc/pdf_shim.h`, encrypted PDF unlocking (`PdfOpenError::PasswordRequired`), page-range parsing, preview rendering, and multi-page PWG/URF/PDF job submission.
- `src/window.rs`: `AdwNavigationSplitView` UI, non-blocking background discovery/probe workers, ink swatches, IPP capability inspector, Test Print confirmation/toast flow, manual IP/URI dialog with undoable removal, drag-and-drop PDF opening, and `AdwShortcutsDialog`.
- `src/print_dialog.rs`: Live PDF Print Preview dialog with pan/zoom, keyboard/scroll shortcuts, password prompt (`AdwPasswordEntryRow`), copies/page range, and printer-driven IPP options.
- `src/test_page.rs`: Cairo vector diagnostic test page renderer, PNG export, `IMPRINT_DRY_RUN` guard, and unit tests.
- `src/storage.rs`: Atomic, schema-versioned persistent configuration for manually added printers in `$XDG_CONFIG_HOME/imprint/printers.conf` (`glib::KeyFile` `[manual]` / `[manual:<id>]`, `0o700`/`0o600` permissions, `fsync` + `.bak` recovery, forward-compatible preservation of unknown keys/groups).
- `src/i18n.rs`: GNU `gettext` bindings (`init`, `tr`, `ntr`, `tr_fmt`, `ntr_fmt`) and catalog completeness/live lookup tests.
- `csrc/cups3_shim.{h,c}` & `csrc/pdf_shim.{h,c}`: Thread-safe C shims wrapping `libcups 3.0` and `poppler-glib`.
- `po/`: `LINGUAS`, `imprint.pot` template, and compiled `.po` translation catalogs (`es`, `pt`, `fr`, `de`).
- `tests/mock_ipp_test.sh`: End-to-end mock IPP integration test harness powered by `libcups` `ippeveprinter` (covers discovery/probe, PWG Raster, Apple Raster URF, multi-page PDF, and password-protected PDF checks).
- `.github/`: CI (`x86_64` + `aarch64` Fedora builds + metadata checks), Dependabot, auto-merge, PR template, and tag-triggered Flatpak OSTree/Pages release workflow.
- `build.rs`: Probes `cups3` and `poppler-glib`, compiles the C shims with `cc`, and compiles `.po` catalogs with `msgfmt --check --strict`.
- `data/`: `.desktop` entry, AppStream `.metainfo.xml`, `data/screenshots/`, and `hicolor` scalable + symbolic SVG icons.
- `io.github.marcomsousa.Imprint.yml`: Local/upstream Flatpak development manifest (`--share=network`, `--system-talk-name=org.freedesktop.Avahi`).
- `build-aux/gen-cargo-sources.py` & `build-aux/cargo-sources.json`: Deterministic offline Cargo vendor manifest generator from `Cargo.lock`.
- `CHANGELOG.md`: Semantic release history (`Keep a Changelog` format).

## Build, Test & Verification Commands

- **Safety rule for all tests:** Never send unrequested physical print jobs to real network printers during automated or agent runs. Always set `IMPRINT_DRY_RUN=1` (or `--dry-run`) or point only to ephemeral local `ippeveprinter` instances.

- **Regenerate offline Cargo sources** (required whenever `Cargo.lock` changes):
  ```bash
  python3 build-aux/gen-cargo-sources.py
  ```
- **Run Rust linter, unit tests, and mock IPP integration suite** (in an environment with `libcups` 3.0, `poppler-glib`, `gettext`, and `ippeveprinter`, or inside the Flatpak SDK build environment):
  ```bash
  cargo clippy --all-targets -- -D warnings
  cargo test --verbose
  cargo build --release --verbose
  ./tests/mock_ipp_test.sh ./target/release/imprint
  ```
- **Validate desktop entry and AppStream MetaInfo:**
  ```bash
  desktop-file-validate data/io.github.marcomsousa.Imprint.desktop
  appstreamcli validate --pedantic --explain data/io.github.marcomsousa.Imprint.metainfo.xml
  ```
- **Build and install Flatpak locally:**
  ```bash
  flatpak run org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
  ```
- **Lint Flatpak manifest:**
  ```bash
  flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest io.github.marcomsousa.Imprint.yml
  ```
- **Run headless sandbox verification & dry-run CLI checks:**
  ```bash
  flatpak run io.github.marcomsousa.Imprint --discover-cli
  flatpak run io.github.marcomsousa.Imprint --probe 192.0.2.10
  IMPRINT_DRY_RUN=1 flatpak run io.github.marcomsousa.Imprint --test-print 192.0.2.10 --dry-run
  IMPRINT_DRY_RUN=1 flatpak run io.github.marcomsousa.Imprint --print-pdf 192.0.2.10 sample.pdf --dry-run
  ```
- **Launch GUI:**
  ```bash
  flatpak run io.github.marcomsousa.Imprint
  ```

## Technical Invariants & Pitfalls

1. **Single service type per `cupsDNSSDBrowseNew` call:** `libcups 3.0` uses commas for DNS-SD subtypes, not multiple service types. Always run separate browsers for `_ipps._tcp` and `_ipp._tcp`.
2. **Never manage DNS-SD handles inside callbacks:** Never call `cupsDNSSDResolveNew`, `cupsDNSSDResolveDelete`, or `cupsDNSSDQueryDelete` inside `browse_cb`, `resolve_cb`, or `query_cb` — doing so deadlocks `dnssd->rwlock`. Queue work under a mutex and create/delete handles from the polling thread.
3. **`.local` mDNS resolution inside Flatpak:** Flatpak's `/etc/nsswitch.conf` omits `nss-mdns`, so `getaddrinfo()` / `httpConnectURI()` cannot resolve `*.local` hostnames. `csrc/cups3_shim.c` resolves `.local` hosts via `cupsDNSSDQueryNew` (`CUPS_DNSSD_RRTYPE_A` / `CUPS_DNSSD_RRTYPE_AAAA`) over Avahi D-Bus before connecting with `httpConnectURI(..., require_ca=false)` and falling back from `ipps://` to `ipp://` if needed.
4. **Deduplication:** Printers often advertise across multiple interfaces and protocols (IPv4 + IPv6, Ethernet + Wi-Fi, `_ipps._tcp` + `_ipp._tcp`). Deduplicate by `(name, regtype, domain)` before resolving and by `UUID` (or `(host, name)`) after resolving.
5. **Non-blocking UI & Portal Security:** Run all DNS-SD, IPP, and PDF print I/O on background threads (`std::thread::spawn`). Never request `--filesystem=home`; use `GtkFileDialog` (`xdg-desktop-portal`) for local files.
6. **Icon Theme Portability:** Prefer the bundled `io.github.marcomsousa.Imprint-symbolic` icon over Adwaita-only device icon names (such as `printer-network-symbolic`) that may be missing in host icon themes.
7. **Persistent Config Integrity (`src/storage.rs`):** Manual printers are stored in `$XDG_CONFIG_HOME/imprint/printers.conf` under `[manual]` / `[manual:<id>]`. Preserve unknown sections/keys (`schema-version` forward compatibility), validate IPP/IPPS URIs on read, and always perform atomic `fsync` + `.bak` writes with `0o700`/`0o600` permissions.
8. **GNU Gettext & Headless CLI Output (`src/i18n.rs`):** Only initialize `i18n::init()` on the GUI path so CLI subcommands (`--discover-cli`, `--probe`, etc.) keep deterministic English output for scripts and `tests/mock_ipp_test.sh`. Keep pure-English helper methods (`label`, `friendly_option_label`, `friendly_media_label`) alongside `*_ui_label` helpers so unit tests remain thread-safe under parallel execution. Note that `glibc` ignores `LANGUAGE` under `C` / `C.UTF-8` / `POSIX`, so live lookup tests use `LC_ALL=en_US.UTF-8`. Whenever adding or changing UI strings, update `po/imprint.pot` and all `po/<lang>.po` catalogs listed in `po/LINGUAS`.

## Git, PR & Flathub Rules

- **Branch Protection & PR-First Workflow:** The `main` branch is protected (`enforce_admins: true`, required checks: `Build, Unit Tests, Clippy & Mock IPP`, `Build, Unit Tests, Clippy & Mock IPP (aarch64)`, and `Verify Version, Changelog & Cargo Sources`). Never push directly to `main`; always create a focused feature/fix/docs branch, open a Pull Request using `.github/pull_request_template.md`, and wait for CI checks before merging.
- **Changelog & Release Policy:** Do **not** modify `CHANGELOG.md` in regular feature, fix, or documentation PRs (parallel PRs editing `## [Unreleased]` cause unnecessary merge conflicts). Update `CHANGELOG.md`, bump the semantic version in `Cargo.toml`, `Cargo.lock`, `data/io.github.marcomsousa.Imprint.metainfo.xml`, and `po/*.{pot,po}` (`Project-Id-Version`) only inside dedicated release PRs (`chore/release-vX.Y.Z`) before pushing an annotated `vX.Y.Z` tag.
- **Clean Staging:** Always stage specific files (`git add <files>`) rather than blind `git add -A`, and never commit build artifacts (`target/`, `builddir/`, `repo/`, `.flatpak-builder/`).
- **Agent Restraint:** Never commit, push, merge PRs, or trigger releases without explicit user instruction.
- **Flathub Generative AI Policy:** `io.github.marcomsousa.Imprint.yml` is strictly for local/upstream development. Any Flathub submission manifest, patches, and Flathub PR descriptions must be authored manually by a human without AI assistance, and AI assistance in upstream source/docs must be disclosed in the submission.

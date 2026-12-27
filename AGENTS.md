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

- `src/lib.rs`: Library root exporting internal and public modules shared by the binary and integration tests.
- `src/main.rs`: Application entry point, GTK/Adwaita startup (`HANDLES_OPEN`), application-level keyboard shortcuts, and headless CLI modes (`--discover-cli [--json]`, `--probe <target> [--json]`, `--identify <target> [--action <action>] [--message <text>] [--dry-run]`, `--test-print <target>`, `--print-pdf <target> <file.pdf>`, `--diagnostics <target>`, `--help`/`-h`, `--version`/`-V`).
- `src/bg.rs`: Zero-dependency event-driven background dispatch (`spawn_once`, `spawn_stream`) using a main-thread `thread_local!` callback registry + `glib::MainContext::default().invoke(...)` (no polling timers, no extra crates).
- `src/cups.rs`: Safe Rust wrappers over `csrc/cups3_shim.h`, URI normalization & parsing (`parse_ipp_uri_parts`), local/remote raster config builders (`build_raster_config_from_details`), chunked streaming jobs (`LiveRasterJob`), `identify_printer`, marker helpers, UI/CLI label formatters, and unit tests.
- `src/pdf.rs`: Safe Rust wrappers over `csrc/pdf_shim.h`, encrypted PDF unlocking (`PdfOpenError::PasswordRequired`), page-range parsing & compression (`compress_page_ranges`), preview rendering, and `print_pdf_document` (reuses `Arc<Mutex<PdfDocument>>`, streams raster via `LiveRasterJob` with mid-job cancellation, pads odd-page duplex emulated copies with a blank white back page, and forwards direct-PDF `orientation-requested`/`print-scaling`/`page-ranges`).
- `src/window.rs`: `AdwNavigationSplitView` UI, event-driven background workers via `src/bg.rs`, `merge_discovered_printers` (preserves cached `PrinterDetails` and deduplicates by `uri`, `uuid`, or `(host, port, resource)`), ink swatches, IPP capability inspector, contextual printer menus, Identify-Printer, privacy-redacted diagnostics export, Test Print confirmation/toast flow, manual IP/URI dialog with undoable removal, drag-and-drop PDF opening, and `AdwShortcutsDialog`.
- `src/print_dialog.rs`: Live PDF Print Preview dialog with responsive `AdwOverlaySplitView` + `AdwBreakpoint` (`MaxWidth 720 Sp`), header options toggle button, crisp HiDPI/debounced zoomed preview (`1280..=2560`), pan/zoom & keyboard/scroll shortcuts, mid-job cancellation, password prompt (`AdwPasswordEntryRow`, password dropped immediately after unlock), duplex physical sheet count, copies/page range, and printer-driven IPP options.
- `src/test_page.rs`: Cairo vector diagnostic test page renderer, PNG export, local `build_raster_config_from_details` reuse, `IMPRINT_DRY_RUN` guard, and unit tests.
- `src/diagnostics.rs`: Privacy-redacted, GitHub-safe printer diagnostics report generator used by both GUI export and `--diagnostics`.
- `src/storage.rs`: Atomic, schema-versioned persistent configuration for manually added printers in `$XDG_CONFIG_HOME/imprint/printers.conf` (`glib::KeyFile` `[manual]` / `[manual:<id>]`, `0o700`/`0o600` permissions, `fsync` + `.bak` recovery, forward-compatible preservation of unknown keys/groups).
- `src/i18n.rs`: GNU `gettext` bindings (`init`, `tr`, `ntr`, `tr_fmt`, `ntr_fmt`) and catalog completeness/live lookup tests.
- `csrc/cups3_shim.{h,c}` & `csrc/pdf_shim.{h,c}`: Thread-safe C shims wrapping `libcups 3.0` (including `connect_uri_with_fallback`, `imprint_build_raster_config`, and `ImprintLiveRasterJob`) and `poppler-glib`.
- `po/`: `LINGUAS`, `imprint.pot` template, and compiled `.po` translation catalogs (`es`, `pt`, `fr`, `de`, `it`).
- `tests/mock_ipp.rs`, `tests/ui_headless.rs` & `tests/fixtures/`: Native Rust integration tests powered by ephemeral `libcups` `ippeveprinter` instances (25 end-to-end tests covering probe, JSON/CLI flags, dry-run guards, PWG Raster, Apple Raster URF, streaming odd-page duplex blank-back padding, mid-job cancellation, direct-PDF attributes, and encrypted PDFs) plus GTK4 Broadway headless UI tests asserting zero forbidden GTK/Adwaita warnings.
- `fuzz/`: Standalone `cargo-fuzz` targets.
- `.github/`: CI (`x86_64` + `aarch64` Fedora builds, `Flatpak Build, Lint & Sandbox Smoke Test`, metadata/PO checks), CodeQL (Rust, C/C++, Actions), FOSSA, Dependabot, auto-merge, PR template, and tag-triggered Flatpak OSTree/Pages release workflow.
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
- **Run Rust linter, unit tests, mock IPP, and headless UI tests** (in an environment with `libcups` 3.0, `poppler-glib`, `gettext`, `ippeveprinter`, and `gtk4-broadwayd`, or inside `org.gnome.Sdk//51` with `--user --env=FLATPAK_ENABLE_SDK_EXT=rust-stable --system-talk-name=org.freedesktop.Avahi`):
  ```bash
  cargo clippy --all-targets -- -D warnings
  cargo test --verbose
  cargo test --test ui_headless
  cargo test --release --test mock_ipp --verbose
  ```
- **Validate desktop entry, AppStream MetaInfo, and PO catalogs** (always pass a temp file to `msgfmt -o`, never `-o /dev/null`):
  ```bash
  desktop-file-validate data/io.github.marcomsousa.Imprint.desktop
  appstreamcli validate --pedantic --explain data/io.github.marcomsousa.Imprint.metainfo.xml
  MO_TMP=$(mktemp); trap 'rm -f "$MO_TMP"' EXIT
  for lang in $(cat po/LINGUAS); do msgfmt --check --strict -o "$MO_TMP" "po/${lang}.po"; done
  ```
- **Build and install Flatpak locally:**
  ```bash
  flatpak run --user org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
  ```
- **Lint Flatpak manifest & AppStream metadata:**
  ```bash
  flatpak run --user --command=flatpak-builder-lint org.flatpak.Builder manifest io.github.marcomsousa.Imprint.yml
  flatpak run --user --command=flatpak-builder-lint org.flatpak.Builder appstream data/io.github.marcomsousa.Imprint.metainfo.xml
  ```
- **Run headless sandbox verification & dry-run CLI checks:**
  ```bash
  flatpak run io.github.marcomsousa.Imprint --help
  flatpak run io.github.marcomsousa.Imprint --version
  flatpak run io.github.marcomsousa.Imprint --discover-cli --json
  flatpak run io.github.marcomsousa.Imprint --probe 192.0.2.10 --json
  flatpak run io.github.marcomsousa.Imprint --diagnostics 192.0.2.10
  IMPRINT_DRY_RUN=1 flatpak run io.github.marcomsousa.Imprint --identify 192.0.2.10 --action flash --dry-run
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
4. **Deduplication:** Printers often advertise across multiple interfaces and protocols (IPv4 + IPv6, Ethernet + Wi-Fi, `_ipps._tcp` + `_ipp._tcp`). Deduplicate by `(name, regtype, domain)` before resolving and by `UUID` (or `(host, name)`) after resolving. In the UI (`merge_discovered_printers` in `src/window.rs`), preserve cached `PrinterDetails` across discovery refreshes and deduplicate manual vs. discovered printers by `uri`, `uuid`, or `(host, port, resource)` — never bare `host` (so distinct queues or ports on the same host stay separate).
5. **Non-blocking UI, Responsive Dialogs & Portal Security:** Run all DNS-SD, IPP, and PDF print I/O on background threads using `src/bg.rs` (`glib::MainContext::default().invoke(...)`, zero polling timers, zero extra crates). When attaching an `AdwBreakpoint` to an `AdwDialog`, always set explicit `width_request` and `height_request` (e.g., `360×294`) so Libadwaita emits no minimum-size warning in `tests/ui_headless.rs`. Never request `--filesystem=home`; use `GtkFileDialog` (`xdg-desktop-portal`) for local files.
6. **Icon Theme Portability:** Prefer the bundled `io.github.marcomsousa.Imprint-symbolic` icon over Adwaita-only device icon names (such as `printer-network-symbolic`) that may be missing in host icon themes.
7. **Persistent Config Integrity (`src/storage.rs`):** Manual printers are stored in `$XDG_CONFIG_HOME/imprint/printers.conf` under `[manual]` / `[manual:<id>]`. Preserve unknown sections/keys (`schema-version` forward compatibility), validate IPP/IPPS URIs on read, and always perform atomic `fsync` + `.bak` writes with `0o700`/`0o600` permissions.
8. **GNU Gettext & Headless CLI Output (`src/i18n.rs`):** Only initialize `i18n::init()` on the GUI path so CLI subcommands (`--discover-cli`, `--probe`, etc.) keep deterministic English output for scripts and `tests/mock_ipp.rs`. Keep pure-English helper methods (`label`, `friendly_option_label`, `friendly_media_label`) alongside `*_ui_label` helpers so unit tests remain thread-safe under parallel execution. Note that `glibc` ignores `LANGUAGE` under `C` / `C.UTF-8` / `POSIX`, so live lookup tests use `LC_ALL=en_US.UTF-8`. Whenever adding or changing UI strings, update `po/imprint.pot` and all `po/<lang>.po` catalogs listed in `po/LINGUAS`. Avoid `msgfmt -o /dev/null` (fails with `error opening /dev/null.mo`); pass a temporary output file instead.
9. **Streaming Raster & Duplex Copy Emulation (`csrc/cups3_shim.c`, `src/pdf.rs`):** `libcups 3.0` uses `CUPS_LENGTH_VARIABLE` (not `CUPS_LENGTH_CHUNKED`) for chunked `cupsSendRequest` + `cupsRasterOpenIO` streaming. Abort an in-flight streaming job by setting `write_failed = true` before `cupsRasterClose` and closing `http_t` (never send a second IPP request on a half-streamed socket). When emulating multiple copies on a duplex job with an odd page count (`emulate_copies && is_duplex && pages_per_copy % 2 == 1`), insert a blank white back page between copies so each copy starts on a fresh front sheet.
10. **Desktop & AppStream Metadata (`data/`):** Keep `<description>` in plain, user-facing language (avoid toolkit/library jargon). Every `<summary>` (default and every `xml:lang`) must be `<= 35` characters with no trailing period `.`. Place `xml:lang="..."` on individual `<summary>`, `<p>`, `<li>`, and `<caption>` tags — never on `<description>` or `<ul>`. Every `.desktop` `Keywords[lang]=` value must end with `;`.

## Git & PR Rules

- **Branch Protection & PR-First Workflow:** The `main` branch is protected (`enforce_admins: true`, required checks: `Build, Unit Tests, Clippy & Mock IPP`, `Build, Unit Tests, Clippy & Mock IPP (aarch64)`, and `Verify Version, Changelog & Cargo Sources`, alongside `Flatpak Build, Lint & Sandbox Smoke Test`, `CodeQL`, and `FOSSA`). Never push directly to `main`; always create a focused feature/fix/docs branch, open a Pull Request using `.github/pull_request_template.md`, and wait for CI checks before merging.
- **Changelog & Release Policy:** Do **not** modify `CHANGELOG.md` in regular feature, fix, or documentation PRs (parallel PRs editing `## [Unreleased]` cause unnecessary merge conflicts). Update `CHANGELOG.md`, bump the semantic version in `Cargo.toml`, `Cargo.lock`, `data/io.github.marcomsousa.Imprint.metainfo.xml`, and `po/*.{pot,po}` (`Project-Id-Version`) only inside dedicated release PRs (`chore/release-vX.Y.Z`) before pushing an annotated `vX.Y.Z` tag.
- **Clean Staging:** Always stage specific files (`git add <files>`) rather than blind `git add -A`, and never commit build artifacts (`target/`, `builddir/`, `repo/`, `.flatpak-builder/`).
- **Agent Restraint:** Never commit, push, merge PRs, or trigger releases without explicit user instruction.

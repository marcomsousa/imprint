# Changelog

All notable changes to **Imprint** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.1] - 2027-01-02

### Fixed
- **Landscape sheet orientation in Print Preview and raster output:** Oriented the sheet itself to landscape with upright PDF pages instead of rotating pages sideways inside a portrait sheet, mapping physical margins across `-90°` CCW rotation and handling anisotropic DPI and square media cleanly (`csrc/pdf_shim.c`, `src/pdf.rs`, `tests/mock_ipp.rs`, `tests/ui_headless.rs`) (#50).
- **Print Preview dialog header:** Removed the duplicate window close (`×`) button from the `AdwDialog` header bar (`header.set_show_end_title_buttons(false)`) alongside Cancel and Print (#51).

### Changed
- **Flathub Quality Guidelines polish (icon, branding & screenshots):** Refined the scalable app icon footprint and dark-background contrast, switched primary branding colors to coral/terracotta (`#e67e6e` light / `#7f2c22` dark), and refreshed all three light/dark screenshots (`main-window.png`, `print-preview.png`, `ipp-capabilities.png`) with default `:close` window controls, Mutter-style drop shadows and rounded corners, realistic demo content, updated captions across all languages, and pinned AppStream image URLs to commit `b8ccd2c7e5fb6339c260bbccdbfa2156a57a4c07` (#51).

## [0.7.0] - 2027-01-01

### Added
- **Paper trays, borderless printing & sheet layout controls:** Added paper tray selection (`media-source`), borderless printing with hardware-margin-aware scaling (emitting a single `media-col` with zero margins when borderless is enabled and omitting conflicting bare `media`), N-up sheet layouts (1-up, 2-up, 4-up), odd/even page filtering, and reverse page order across `csrc/cups3_shim.c`, `src/cups.rs`, `csrc/pdf_shim.c`, `src/pdf.rs`, `src/print_dialog.rs`, `src/window.rs`, `src/diagnostics.rs`, and `--print-pdf` CLI flags (`--media-source`, `--borderless`, `--nup`, `--page-set`, `--reverse`) (#47).
- **Shared preview/raster imposition pipeline & tests:** Added `imprint_pdf_render_sheet()` / `build_print_sheets()` so Print Preview and raster output share margin inset, N-up grid, rotation, and filtering logic, rejecting imposition on direct-PDF-only printers while resolving `media-col.media-size` for 1-up direct PDF jobs. Updated `po/imprint.pot` and all translations (`es`, `pt`, `fr`, `de`, `it`), added 7 `mock_ipp` tests (32 total) with `BorderlessTrays`/`MarginedNoSource` profiles, and added `ui_headless` Scenario 8c (#47).

### Changed
- **Screenshots, README & store metadata:** Refreshed v0.6.0 and v0.7.0 light/dark screenshots and updated `README.md` with the new print options, `--print-pdf` flags, and technical deep-dive link (#41, #46, #48). Promoted `driverless` and `pdf` in Flathub keywords (#44).
- **CI & dependencies:** Auto-synced `build-aux/cargo-sources.json` for Dependabot Cargo updates (#43), added retries for network-dependent AppStream validation steps (#45), and bumped `cc` from `1.14.0` to `1.15.0` (#42).

## [0.6.0] - 2026-12-27

### Added
- **Streaming raster printing & mid-job cancellation:** Stream multi-page PWG Raster (`image/pwg-raster`) and Apple Raster (`image/urf`) jobs incrementally over HTTP chunked transfer (`CUPS_LENGTH_VARIABLE` + `cupsRasterOpenIO` via `ImprintLiveRasterJob` / `cups::LiveRasterJob`), reducing memory usage to O(1 page) and enabling clean cancellation from Print Preview via Cancel, Escape, or closing the dialog (#33).
- **Italian translation & localized store metadata:** Added complete Italian (`it`) UI translation (#30) and localized `Comment`/`Keywords` in `.desktop` plus `summary`, `description`, and screenshot captions in AppStream MetaInfo across Spanish (`es`), Portuguese (`pt`), French (`fr`), German (`de`), and Italian (`it`) (#33).
- **CLI completeness:** Added `-h`/`--help`, `-V`/`--version`, `--identify <ip-or-uri> [--action <action>] [--message <text>] [--dry-run]`, and `--json` output for `--discover-cli` and `--probe <target>` (#33).
- **Expanded testing & Flatpak CI:** Added Flatpak Build, Lint & Sandbox Smoke Test CI job, upgraded release smoke checks, expanded `tests/mock_ipp.rs` to 25 end-to-end `ippeveprinter` tests (streaming odd-page duplex blank-back padding, mid-job cancel, direct-PDF attributes, CLI JSON/flags), and added Print Preview + encrypted unlock scenario to `tests/ui_headless.rs` (#32, #33).

### Changed
- **Refreshed app icons:** Replaced the generic top-tray scalable icon with a merged design combining the rounded Adwaita-blue printer body, CMY ink dots, and status LED with wireless mDNS/Wi-Fi signal arcs and a CMYK calibration strip, paired with a matching pure-filled `16×16` symbolic icon (#39).
- **Responsive Print Preview & event-driven UI:** Replaced `gtk::Paned` with `adw::OverlaySplitView` + `adw::Breakpoint` (`MaxWidth 720 Sp`) and header options toggle button, added HiDPI/debounced zoomed preview (`1280..=2560`), reused the unlocked `Arc<Mutex<PdfDocument>>` (dropping `pdf_password` immediately after unlock), displayed physical sheet counts in duplex summaries, and replaced all `mpsc` + `timeout_add_local` polling loops with zero-dependency `src/bg.rs` (`glib::MainContext::default().invoke(...)`) (#33).
- **Printing engine & C shim cleanup:** Added zero-round-trip local raster config builder (`imprint_build_raster_config` / `cups::build_raster_config_from_details`) to avoid redundant `Get-Printer-Attributes` calls before printing and consolidated `connect_uri_mdns_aware` + fallback retry logic into `connect_uri_with_fallback(...)` (#33).
- **Metadata & docs:** Rewrote AppStream `<description>` in plain user-facing language, shortened app `<summary>` under 35 characters (#29), and updated `AGENTS.md` to reflect current architecture and invariants (#38).

### Fixed
- **URI port/resource parsing:** Parsed `port` and `resource` from `details.active_uri` via `cups::parse_ipp_uri_parts` instead of hardcoding `631` / `"/ipp/print"` on manual printers and CLI `--diagnostics` (#33).
- **Duplex sheet math & odd-page copy padding:** Fixed physical sheet calculation (`pages_per_copy.div_ceil(2) * copies`) and inserted a blank white back page between emulated copies on odd-page duplex jobs so each copy starts on a fresh front sheet (#33).
- **Direct PDF IPP attributes:** Forwarded `orientation-requested`, `print-scaling`, and `page-ranges` (`ippAddRanges`) when submitting direct `application/pdf` jobs (#33).
- **Discovery cache & multi-queue deduplication:** Preserved cached `PrinterDetails` across discovery refreshes and deduplicated manual vs. discovered printers by `uri`, `uuid`, or `(host, port, resource)` rather than bare `host` (`merge_discovered_printers`) (#33).

## [0.5.2] - 2026-12-23

### Changed
- **Flathub publication & documentation:** Promoted official Flathub installation (`io.github.marcomsousa.Imprint`), official button, and Flathub Downloads badge in `README.md`, release notes, and the GitHub Pages index while retaining the GPG-signed GitHub Pages OSTree repository as a fallback mirror (#27).
- **AppStream metadata:** Pinned `<screenshot>` image URLs in `data/io.github.marcomsousa.Imprint.metainfo.xml` to immutable commit references and updated CI validation accordingly (#27).
- **CI maintenance:** Bumped `github/codeql-action/upload-sarif` from `4.39.3` to `4.39.7` in `.github/workflows/scorecard.yml` (#26).

## [0.5.1] - 2026-12-19

### Added
- **Security & compliance tooling:** Added OpenSSF Scorecard workflow and README badge, FOSSA license compliance badge, `SECURITY.md` disclosure policy, CodeQL SAST workflows (`rust`, `c-cpp` for `csrc/*.c`, and `actions`), and standalone `cargo-fuzz` targets under `fuzz/` (#21, #22, #23, #24).
- **Release artifact verification:** Added detached GPG signature (`imprint.flatpakref.asc`), SLSA build provenance attestation (`actions/attest-build-provenance`), and Immutable Release guards in `.github/workflows/release.yml` (#22, #23).

### Changed
- Refocused `README.md` on driverless printing and immutable/atomic Linux desktops (#18).
- Hardened GitHub Actions workflows with 40-char commit SHA pinning, least-privilege token permissions, and `persist-credentials: false` (#22).

### Fixed
- Bounded HTTP I/O timeouts in `csrc/cups3_shim.c` and deduplicated concurrent printer probes in `src/window.rs` (#19).
- Cleared CodeQL `rust/cleartext-logging` warning in `src/diagnostics.rs` unit tests (#23).

## [0.5.0] - 2026-12-13

### Added
- **Contextual printer action menus:** Added a primary **Print PDF…** button and vertical **`⋮`** (`view-more-symbolic`) actions menu in the **Overview & Connection** header suffix, plus a matching sidebar right-click context menu (`GtkPopoverMenu`) with capability-gated actions (**Print PDF…**, **Test Print**, **Identify Printer**, **Export Diagnostics…**, **Open Web Interface**, and **Remove Printer**).
- **IPP `Identify-Printer` support:** Query `operations-supported` and `identify-actions-supported` in `csrc/cups3_shim.c` / `src/cups.rs` and trigger `IPP_OP_IDENTIFY_PRINTER` (`0x003c`) directly from the printer menus (with `IMPRINT_DRY_RUN` support).
- **Privacy-redacted diagnostics export:** Added `src/diagnostics.rs`, **Export Diagnostics…** (`GtkFileDialog::save`), and CLI `--diagnostics <ip-or-uri>` to generate GitHub-safe capability reports with local IPs, hostnames, UUIDs, locations, custom names, and URLs redacted.
- **Native Rust mock IPP & headless GTK4 UI test suites:** Replaced `tests/mock_ipp_test.sh` with `tests/mock_ipp.rs` (#12) and added `tests/ui_headless.rs` running GTK4/Libadwaita under `gtk4-broadwayd` + `IMPRINT_DRY_RUN=1` to verify all menus, buttons, dialogs, right-click popover regressions, and warning gates in CI (#16).
- **Updated translations:** Added complete Spanish (`es`), Portuguese (`pt`), French (`fr`), and German (`de`) translations and live `gettext` tests for all new printer action and diagnostics strings.

### Changed
- Removed **Print PDF…** and **Test Print** from the detail header bar (preventing narrow-window `AdwToastOverlay` width overflow warnings) and removed duplicate **Open PDF…** from the top hamburger menu while keeping `Ctrl+O` / `Ctrl+P` active.
- Added privacy-safe application screenshots (showing live ink levels and example IPs) and refined feature descriptions in `README.md` (#14, #15).

### Fixed
- Replaced `pull_request_target` with `workflow_run` in `.github/workflows/dependabot-automerge.yml` to comply with GitHub Actions security policy (#13).

## [0.4.0] - 2026-12-13

### Added
- **Internationalization (GNU gettext):** Added full UI translation support (`src/i18n.rs`, `po/LINGUAS`, `po/imprint.pot`, compiled `.mo` catalogs in `build.rs` and Flatpak) with complete translations for **Spanish (`es`)**, **Portuguese (`pt`)**, **French (`fr`)**, and **German (`de`)** alongside the English source locale, verified by catalog completeness, placeholder-parity, pluralization, and live `dgettext`/`dngettext` unit tests.
- **Password-protected PDF support:** Detect encrypted PDFs via Poppler-GLib (`POPPLER_ERROR_ENCRYPTED`), prompt with an `AdwPasswordEntryRow` unlock dialog (with inline wrong-password retry) before opening Print Preview, support `--password` / `IMPRINT_PDF_PASSWORD` in CLI `--print-pdf`, and add encrypted PDF unit and mock IPP integration tests.
- **Persistent manual printers:** Manually added IP/URI printers are persisted atomically via `glib::KeyFile` in `$XDG_CONFIG_HOME/imprint/printers.conf` under `[manual]` / `[manual:<id>]` sections (`src/storage.rs`) with schema versioning, `0o700`/`0o600` private permissions, `fsync` + `.bak` automatic recovery, forward-compatible preservation of unknown sections/keys, and offline fallback if DNS-SD discovery is unavailable.
- **Keyboard shortcuts & shortcuts dialog:** Added `AdwShortcutsDialog` (`Ctrl+?`), app accelerators (`Ctrl+R`/`F5` refresh, `Ctrl+O`/`Ctrl+P` Open PDF, `Ctrl+N` Add printer, `Ctrl+T` Test print, `Ctrl+Q` Quit), and Print Preview navigation/zoom shortcuts (`PageUp`/`PageDown`/`Left`/`Right`, `Ctrl++`/`-`/`0`, `Ctrl+Scroll`, `Ctrl+Enter`, `Escape`).
- **Flathub metadata & `aarch64` CI validation:** Added AppStream screenshots, hardware/display requirements, refined `.desktop` categories, and native `aarch64` CI build, Clippy, unit test, and mock IPP verification (`ubuntu-24.04-arm`).
- **Contributor & agent documentation:** Added `CONTRIBUTING.md` and `.github/pull_request_template.md`, and updated `AGENTS.md` for external contributors and coding agents.

### Fixed
- Removed the hardcoded local IP address pre-filled in the **Add Printer by IP or URI** dialog and replaced CLI examples in `README.md` with a generic example address.

## [0.3.0] - 2026-12-12

### Added
- **PDF printing & multi-page raster streaming:** Added `csrc/pdf_shim.c` (`poppler-glib` via bundled `poppler 26.12.0` and `poppler-data 0.4.12` in Flatpak) and `src/pdf.rs` to open PDFs, parse page ranges, and stream multi-page PWG Raster (`image/pwg-raster`), Apple Raster (`image/urf`), or direct `application/pdf` jobs over IPP (`Create-Job`/`Send-Document` with `Print-Job` fallback).
- **Interactive Print Preview & dynamic IPP Printer Options dialog (`src/print_dialog.rs`):** Live paginated preview canvas with page navigation, zoom/fit controls, monochrome visual preview, and printer-driven controls for copies, custom page ranges, color mode, two-sided printing, paper size, media type, print quality, DPI resolution, orientation (`auto`, `portrait`, `landscape`), and scaling (`fit`, `actual size`, `fill`).
- **Portal file selection, Drag & Drop, and desktop integration:** Added **Print PDF…** (`Ctrl+O` / `Ctrl+P`, `GtkFileDialog` via `xdg-desktop-portal`), `.pdf` drag-and-drop onto the window, `HANDLES_OPEN` + `MimeType=application/pdf;` desktop integration, and CLI `--print-pdf <ip-or-uri> <file.pdf>` (with `--dry-run` and `--save-preview-png`).
- **Expanded mock IPP & unit test coverage:** Added multi-page PWG Raster / Apple Raster streaming and PDF page-range unit tests plus 4 PDF checks (`[7/10]`–`[10/10]`) in `tests/mock_ipp_test.sh`.
- **Remove manually added printers:** Added inline sidebar and detail-headerbar remove actions for manually added printers with smart selection preservation, **Connection Source** overview metadata, and a 5-second **Undo** toast.

### Changed
- Generalized `README.md` upstream library branding to `libcups 3.0` and documented `main` branch PR/CI protection rules in `AGENTS.md`.

## [0.2.4] - 2026-12-12

### Changed
- Attached `imprint.flatpakref` directly to GitHub Releases (`https://github.com/marcomsousa/imprint/releases/latest/download/imprint.flatpakref`) while keeping the GPG-signed OSTree repository hosted on GitHub Pages for automatic updates and unified release download tracking.

### Removed
- Removed the redundant standalone `imprint-x86_64.flatpak` bundle (and `.sha256`) and the separate GitHub Pages `imprint.flatpakref` install path from the release workflow and `README.md`.

## [0.2.3] - 2026-12-12

### Fixed
- Pointed the GitHub Pages Flatpak repository (`imprint.flatpakref`, `imprint.flatpakrepo`, landing page, release notes, and `README.md`) to `https://marcomsousa.github.io/imprint/`.

## [0.2.2] - 2026-12-12

### Added
- GPG-signed Flatpak OSTree repository (`imprint.flatpakref`, `imprint.flatpakrepo`, and static deltas) published automatically to GitHub Pages (`https://www.gaap.dev/imprint/`), enabling native automatic updates via `flatpak update`, GNOME Software, and KDE Discover.
- GitHub Release & total downloads badges in `README.md`.

## [0.2.1] - 2026-12-12

### Added
- Automated single-file `imprint-x86_64.flatpak` bundle and SHA256 checksum builds in `.github/workflows/release.yml`, allowing direct Flatpak installation from GitHub Releases without cloning the repository.
- Direct GitHub Release Flatpak install instructions in `README.md`.

## [0.2.0] - 2026-12-12

### Added
- **Test Print button** in the printer detail headerbar with an `AdwAlertDialog` confirmation prompt, background IPP job submission, and `AdwToastOverlay` status/error feedback.
- **Direct driverless raster printing engine** in the `libcups 3.0.5` C shim (`csrc/cups3_shim.c`) and Rust wrappers (`src/cups.rs`):
  - `imprint_query_raster_config` to negotiate `image/pwg-raster` or `image/urf`, ready/default PWG media (`pwgMediaForPWG`), resolution, color space, and `Create-Job`/`Send-Document` capability.
  - `imprint_encode_raster_page` for in-memory PWG Raster (`CUPS_RASTER_WRITE_PWG`) and Apple Raster (`CUPS_RASTER_WRITE_APPLE`) encoding via `cupsRasterOpenIO`.
  - `imprint_submit_raster_page` supporting IPP `Create-Job` + `Send-Document` with automatic `Print-Job` fallback.
- **Cairo vector diagnostic test page** (`src/test_page.rs`) featuring corner alignment crosshairs, printer and negotiated raster diagnostics, CMYK/RGB and 10-step grayscale calibration strips, line-weight and typography samples, reported ink/toner supply levels, and a 100 mm physical scale ruler.
- **CLI & safety tooling**: `--test-print <uri> [--dry-run] [--save-png <path>]`, `IMPRINT_DRY_RUN=1` environment safety guard, and negotiated test-print summary in `--probe <uri>`.
- **Automated testing & release infrastructure**: Cairo/raster unit tests, `ippeveprinter` mock IPP integration test suite (`tests/mock_ipp_test.sh`), GitHub Actions CI, Dependabot, Dependabot auto-merge, and tag-triggered GitHub Release workflows.

## [0.1.0] - 2026-12-12

### Added
- Initial Phase 1 release of **Imprint**, a native GTK4 and Libadwaita desktop application powered by `libcups 3.0.5`.
- **Network printer discovery** via separate `_ipps._tcp` and `_ipp._tcp` DNS-SD browsers with thread-safe callback queuing, UUID deduplication, and `ipps://` preference with automatic `ipp://` fallback.
- **Flatpak-aware `.local` mDNS resolution** using `cupsDNSSDQueryNew` (`A`/`AAAA`) over Avahi D-Bus.
- **Live IPP attribute inspection** (`Get-Printer-Attributes`): model, firmware, resolved IP address, printer state/reasons, ink/toner marker swatches and level bars, document formats, PWG/printer resolutions, URF flags, color modes, duplex modes, print qualities, and media types.
- **GTK4 + Libadwaita UI** (`AdwNavigationSplitView`) with responsive narrow-width collapse, manual IP/URI dialog, About dialog, and bundled portable symbolic/scalable icons.
- **Headless CLI verification modes**: `--discover-cli` and `--probe <uri>`.
- Local offline Flatpak development manifest (`io.github.marcomsousa.Imprint.yml`) and deterministic Cargo vendor source generator (`build-aux/gen-cargo-sources.py`).

[Unreleased]: https://github.com/marcomsousa/imprint/compare/v0.7.1...HEAD
[0.7.1]: https://github.com/marcomsousa/imprint/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/marcomsousa/imprint/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/marcomsousa/imprint/compare/v0.5.2...v0.6.0
[0.5.2]: https://github.com/marcomsousa/imprint/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/marcomsousa/imprint/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/marcomsousa/imprint/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/marcomsousa/imprint/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/marcomsousa/imprint/compare/v0.2.4...v0.3.0
[0.2.4]: https://github.com/marcomsousa/imprint/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/marcomsousa/imprint/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/marcomsousa/imprint/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/marcomsousa/imprint/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/marcomsousa/imprint/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/marcomsousa/imprint/releases/tag/v0.1.0

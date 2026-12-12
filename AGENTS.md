# Imprint — Project & Agent Guidelines

**Application ID:** `io.github.marcomsousa.Imprint`  
**Repository:** `https://github.com/marcomsousa/imprint`  
**License:** `GPL-3.0-or-later`

## Project Overview

**Imprint** is a native Linux desktop application for direct, driverless IPP/IPPS network printer discovery and printing built with:
- **UI:** Rust (`gtk4` 0.11 + `libadwaita` 0.9) targeting `org.gnome.Platform//51` (GNOME 51 / GTK 4.24 / Libadwaita 1.10).
- **IPP & DNS-SD Engine:** `OpenPrinting/libcups` `3.0.5` compiled inside the Flatpak sandbox and accessed through a thin, thread-safe C shim (`csrc/cups3_shim.c`) linked via `pkg-config` (`cups3`).
- **Architecture Principle:** Communicate directly with IPP/IPPS printers without legacy PPD files or depending on a host CUPS 2.x daemon, exposing full printer capabilities (e.g. 600 dpi PWG Raster, `auto`/`auto-monochrome` color modes, ink levels, and duplex modes).

## Repository Layout

- `src/main.rs`: Application entry point, GTK/Adwaita startup, and headless `--discover-cli` / `--probe <uri>` / `--test-print <uri>` verification modes.
- `src/cups.rs`: Safe Rust wrappers over `csrc/cups3_shim.h`, URI normalization, raster negotiation/submission, marker/capability helpers, and unit tests.
- `src/test_page.rs`: Cairo vector diagnostic test page renderer, PNG export, `IMPRINT_DRY_RUN` guard, and unit tests.
- `src/window.rs`: `AdwNavigationSplitView` UI, background worker threads for non-blocking network I/O, ink swatches, IPP capability inspector, Test Print confirmation/toast flow, and manual IP/URI dialog.
- `csrc/cups3_shim.h` & `csrc/cups3_shim.c`: C shim around `libcups 3.0.5` (`cups/cups.h`, `cups/dnssd.h`, `cups/http.h`, `cups/ipp.h`, `cups/pwg.h`, `cups/raster.h`).
- `tests/mock_ipp_test.sh`: End-to-end mock IPP integration test harness powered by `libcups` `ippeveprinter`.
- `.github/`: GitHub Actions CI, Dependabot, Dependabot auto-merge, and tag-triggered release workflows.
- `CHANGELOG.md`: Semantic release history (`Keep a Changelog` format).
- `build.rs`: Probes `cups3` via `pkg-config` and compiles `csrc/cups3_shim.c` with `cc`.
- `data/`: `.desktop`, AppStream `.metainfo.xml`, and `hicolor` scalable + symbolic SVG icons.
- `io.github.marcomsousa.Imprint.yml`: Local upstream Flatpak development manifest (`--share=network`, `--system-talk-name=org.freedesktop.Avahi`).
- `build-aux/gen-cargo-sources.py` & `build-aux/cargo-sources.json`: Deterministic offline Cargo vendor manifest generator from `Cargo.lock`.
- `PLAN.md` *(local only)*: Multi-phase roadmap excluded from Git via `.git/info/exclude`.

## Build, Test & Verification Commands

- **Regenerate offline Cargo sources** (whenever `Cargo.lock` changes):
  ```bash
  python3 build-aux/gen-cargo-sources.py
  ```
- **Build and install Flatpak locally:**
  ```bash
  flatpak run org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
  # or using the workspace helper:
  /home/int/arch/.gemini/skills/mm-flatpak/scripts/build.sh io.github.marcomsousa.Imprint.yml
  ```
- **Lint manifest, OSTree repo, and MetaInfo:**
  ```bash
  /home/int/arch/.gemini/skills/mm-flatpak/scripts/lint.sh io.github.marcomsousa.Imprint.yml --metainfo data/io.github.marcomsousa.Imprint.metainfo.xml
  ```
- **Run headless sandbox discovery & IPP probe verification:**
  ```bash
  flatpak run io.github.marcomsousa.Imprint --discover-cli
  flatpak run io.github.marcomsousa.Imprint --probe 192.168.15.161
  ```
- **Launch GUI:**
  ```bash
  flatpak run io.github.marcomsousa.Imprint
  ```

## Technical Invariants & Pitfalls

1. **Single service type per `cupsDNSSDBrowseNew` call:** `libcups 3.0.5` uses commas for DNS-SD subtypes, not multiple service types. Always run separate browsers for `_ipps._tcp` and `_ipp._tcp`.
2. **Never manage DNS-SD handles inside callbacks:** Never call `cupsDNSSDResolveNew`, `cupsDNSSDResolveDelete`, or `cupsDNSSDQueryDelete` inside `browse_cb`, `resolve_cb`, or `query_cb` — doing so deadlocks `dnssd->rwlock`. Queue work under a mutex and create/delete handles from the polling thread.
3. **`.local` mDNS resolution inside Flatpak:** Flatpak's `/etc/nsswitch.conf` omits `nss-mdns`, so `getaddrinfo()` / `httpConnectURI()` cannot resolve `*.local` hostnames. `csrc/cups3_shim.c` resolves `.local` hosts via `cupsDNSSDQueryNew` (`CUPS_DNSSD_RRTYPE_A` / `CUPS_DNSSD_RRTYPE_AAAA`) over Avahi D-Bus before connecting with `httpConnectURI(..., require_ca=false)` and falling back from `ipps://` to `ipp://` if needed.
4. **Deduplication:** Printers often advertise across multiple interfaces and protocols (IPv4 + IPv6, Ethernet + Wi-Fi, `_ipps._tcp` + `_ipp._tcp`). Deduplicate by `(name, regtype, domain)` before resolving and by `UUID` (or `(host, name)`) after resolving.
5. **Non-blocking UI & Portal Security:** Run all DNS-SD and IPP network operations on background threads (`std::thread::spawn`). Never request `--filesystem=home`; use `GtkFileDialog` (`xdg-desktop-portal`) for local files.
6. **Icon Theme Portability:** Prefer the bundled `io.github.marcomsousa.Imprint-symbolic` icon over Adwaita-only device icon names (such as `printer-network-symbolic`) that may be missing in host icon themes like `breeze-dark`.

## Git & Flathub Rules

- **Versioning & Changelog Policy:** Always increment the semantic version in `Cargo.toml`, `Cargo.lock`, and `data/io.github.marcomsousa.Imprint.metainfo.xml`, and record changes in `CHANGELOG.md` before cutting any `vX.Y.Z` release tag.
- **Never commit or push `PLAN.md`:** `PLAN.md` is excluded via `.git/info/exclude`. Always stage specific files (`git add <files>`) instead of blind `git add -A`.
- **Branch Protection & PR-First Workflow:** The `main` branch is protected (`enforce_admins: true`, required status checks: `Build, Unit Tests, Clippy & Mock IPP` and `Verify Version, Changelog & Cargo Sources`). Never push directly to `main`; always create a feature branch, open a Pull Request, and let CI validate all checks before merging.
- **GitHub Identity:** Use account `marcomsousa` (`Marco Sousa <marcomsousa@gmail.com>`). Never commit, push, or open PRs without explicit user confirmation.
- **Flathub Generative AI Policy:** `io.github.marcomsousa.Imprint.yml` is strictly for local/upstream development. Any future Flathub submission manifest, patches, and PR descriptions must be authored manually by a human without AI assistance, and AI assistance in upstream source/docs must be disclosed in the submission.

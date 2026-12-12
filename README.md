# Imprint

[![Latest Release](https://img.shields.io/github/v/release/marcomsousa/imprint)](https://github.com/marcomsousa/imprint/releases/latest)
[![GitHub Downloads](https://img.shields.io/github/downloads/marcomsousa/imprint/total)](https://github.com/marcomsousa/imprint/releases)

Modern GTK4 + Libadwaita desktop application for direct, driverless IPP/IPPS network printer discovery and printing, powered by **libcups 3.0.5** and **Rust (`gtk4-rs`)**.

## Features

- **DNS-SD Discovery (`libcups 3.0.5`):** Discovers `_ipps._tcp` and `_ipp._tcp` printers via Avahi/mDNS, deduplicates multi-interface IPv4/IPv6 advertisements by UUID, and prefers `ipps://` with automatic `ipp://` fallback.
- **Live IPP Capability Probing (`Get-Printer-Attributes`):** Queries model, firmware, resolved IP address, live state, ink/toner marker levels and colors, supported document formats (`image/pwg-raster`, `image/urf`, `image/jpeg`, `application/pdf`), PWG Raster & printer resolutions, color modes (including `auto` and `auto-monochrome`), duplex modes, print qualities, and media types.
- **Direct Driverless Test Print (`0.2.0`):** Renders a vector diagnostic test page with Cairo and submits it directly as PWG Raster (`image/pwg-raster`) or Apple Raster (`image/urf`) via IPP `Create-Job`/`Send-Document` (with `Print-Job` fallback), without PPDs or a host CUPS daemon.
- **Manual IP / URI Lookup:** Add and probe any printer directly by IP address, hostname, or `ipp(s)://` URI.
- **Headless CLI Verification Mode:** Run `--discover-cli`, `--probe <uri>`, or `--test-print <uri> [--dry-run] [--save-png <path>]` directly from the terminal.

See [CHANGELOG.md](CHANGELOG.md) for release history.

## Installing via Flatpak (Automatic Updates)

Install once from the GPG-signed GitHub Pages Flatpak repository — updates arrive automatically via `flatpak update`, GNOME Software, or KDE Discover without cloning or building:

```bash
flatpak install --user https://marcomsousa.github.io/imprint/imprint.flatpakref
flatpak run io.github.marcomsousa.Imprint
```

Alternatively, for offline/manual installs, download the single-file bundle from [GitHub Releases](https://github.com/marcomsousa/imprint/releases/latest):

```bash
flatpak install --user https://github.com/marcomsousa/imprint/releases/latest/download/imprint-x86_64.flatpak
flatpak run io.github.marcomsousa.Imprint
```

## Building & Running via Flatpak

Requirements: `org.flatpak.Builder`, `org.gnome.Platform//51`, `org.gnome.Sdk//51`, and `org.freedesktop.Sdk.Extension.rust-stable//26.08`.

```bash
flatpak run org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
```

Run the GUI:

```bash
flatpak run io.github.marcomsousa.Imprint
```

Run CLI network discovery, probing, or dry-run test print inside the sandbox:

```bash
flatpak run io.github.marcomsousa.Imprint --discover-cli
flatpak run io.github.marcomsousa.Imprint --probe 192.168.15.161
flatpak run io.github.marcomsousa.Imprint --test-print 192.168.15.161 --dry-run
```

## License

Licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE).

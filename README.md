# Imprint

[![Latest Release](https://img.shields.io/github/v/release/marcomsousa/imprint)](https://github.com/marcomsousa/imprint/releases/latest)
[![GitHub Downloads](https://img.shields.io/github/downloads/marcomsousa/imprint/total)](https://github.com/marcomsousa/imprint/releases)

Modern GTK4 + Libadwaita desktop application for direct, driverless IPP/IPPS network printer discovery and printing, powered by **libcups 3.0** and **Rust (`gtk4-rs`)**.

![Imprint main window showing live printer status and IPP capabilities](data/screenshots/main-window.png)

<details>
<summary>PDF Print Preview & dynamic IPP printer options screenshot</summary>

![Imprint interactive PDF Print Preview with live IPP printer options](data/screenshots/print-preview.png)

</details>

## Features

- **DNS-SD Discovery (`libcups 3.0`):** Discovers `_ipps._tcp` and `_ipp._tcp` printers via Avahi/mDNS, deduplicates multi-interface IPv4/IPv6 advertisements by UUID, and prefers `ipps://` with automatic `ipp://` fallback.
- **Live IPP Capability Probing (`Get-Printer-Attributes`):** Queries model, firmware, resolved IP address, live state, ink/toner marker levels and colors, supported document formats (`image/pwg-raster`, `image/urf`, `image/jpeg`, `application/pdf`), PWG Raster & printer resolutions, color modes (including `auto` and `auto-monochrome`), duplex modes, print qualities, and media types.
- **PDF File Printing, Live Preview & Printer Options (`0.3.0`):** Open PDF files via the XDG portal (`GtkFileDialog`), drag-and-drop, or file association, inspect paginated live previews (`poppler-glib` with page navigation, zoom, grayscale preview, orientation, and scaling), and configure live IPP printer options (copies, custom page range, color mode, duplex, paper size, media type, print quality, and DPI up to 600 dpi) before streaming directly over IPP.
- **Direct Driverless Test Print (`0.2.0`):** Renders a vector diagnostic test page with Cairo and submits it directly as PWG Raster (`image/pwg-raster`) or Apple Raster (`image/urf`) via IPP `Create-Job`/`Send-Document` (with `Print-Job` fallback), without PPDs or a host CUPS daemon.
- **Manual IP / URI Lookup:** Add and probe any printer directly by IP address, hostname, or `ipp(s)://` URI.
- **Headless CLI Verification Mode:** Run `--discover-cli`, `--probe <uri>`, `--test-print <uri>`, or `--print-pdf <uri> <file.pdf>` directly from the terminal.

See [CHANGELOG.md](CHANGELOG.md) for release history.

## Installing via Flatpak (Automatic Updates)

Install once from [GitHub Releases](https://github.com/marcomsousa/imprint/releases/latest) — Imprint is fetched from the GPG-signed GitHub Pages OSTree repository and updates arrive automatically via `flatpak update`, GNOME Software, or KDE Discover without cloning or building:

```bash
flatpak install --user https://github.com/marcomsousa/imprint/releases/latest/download/imprint.flatpakref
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
flatpak run io.github.marcomsousa.Imprint --probe 192.168.1.50
flatpak run io.github.marcomsousa.Imprint --test-print 192.168.1.50 --dry-run
flatpak run io.github.marcomsousa.Imprint --print-pdf 192.168.1.50 /path/to/document.pdf --dry-run
```

## License

Licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE).

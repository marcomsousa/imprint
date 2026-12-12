# Imprint

Modern GTK4 + Libadwaita desktop application for direct, driverless IPP/IPPS network printer discovery and printing, powered by **libcups 3.0.5** and **Rust (`gtk4-rs`)**.

## Current Status — Phase 1: Network Discovery & IPP Inspection

Phase 1 focuses on discovering IPP/IPPS printers on the local network and inspecting their real IPP capabilities without relying on legacy PPD files or a local CUPS 2.x daemon:

- **DNS-SD Discovery (`libcups 3.0.5`):** Discovers `_ipps._tcp` and `_ipp._tcp` printers via Avahi/mDNS, deduplicates multi-interface IPv4/IPv6 advertisements by UUID, and prefers `ipps://` with automatic `ipp://` fallback.
- **Live IPP Capability Probing (`Get-Printer-Attributes`):** Queries model, firmware, resolved IP address, live state, ink/toner marker levels and colors, supported document formats (`image/pwg-raster`, `image/urf`, `image/jpeg`, `application/pdf`), PWG Raster & printer resolutions, color modes (including `auto` and `auto-monochrome`), duplex modes, print qualities, and media types.
- **Manual IP / URI Lookup:** Add and probe any printer directly by IP address, hostname, or `ipp(s)://` URI.
- **Headless CLI Verification Mode:** Run `--discover-cli` or `--probe <uri>` to inspect discovery and IPP attributes directly from the terminal.

## Building & Running via Flatpak

Requirements: `org.flatpak.Builder`, `org.gnome.Platform//51`, `org.gnome.Sdk//51`, and `org.freedesktop.Sdk.Extension.rust-stable//26.08`.

```bash
flatpak run org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
```

Run the GUI:

```bash
flatpak run io.github.marcomsousa.Imprint
```

Run CLI network discovery inside the sandbox:

```bash
flatpak run io.github.marcomsousa.Imprint --discover-cli
```

## License

Licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE).

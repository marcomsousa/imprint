# <img src="data/icons/hicolor/scalable/apps/io.github.marcomsousa.Imprint.svg" width="44" height="44" align="absmiddle" alt="Imprint icon" /> Imprint

[![Latest Release](https://img.shields.io/github/v/release/marcomsousa/imprint)](https://github.com/marcomsousa/imprint/releases/latest)
[![Flathub Downloads](https://img.shields.io/flathub/downloads/io.github.marcomsousa.Imprint)](https://flathub.org/apps/io.github.marcomsousa.Imprint)
[![GitHub Downloads](https://img.shields.io/github/downloads/marcomsousa/imprint/total)](https://github.com/marcomsousa/imprint/releases)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-blue.svg)](LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/marcomsousa/imprint/badge)](https://scorecard.dev/viewer/?uri=github.com/marcomsousa/imprint)
[![FOSSA Status](https://app.fossa.com/api/projects/git%2Bgithub.com%2Fmarcomsousa%2Fimprint.svg?type=shield)](https://app.fossa.com/projects/git%2Bgithub.com%2Fmarcomsousa%2Fimprint?ref=badge_shield)

**Print directly to network printers on Linux — no drivers, no CUPS setup, and no system changes required.**

Imprint talks straight to modern Wi-Fi and Ethernet printers from a self-contained user-space Flatpak. Open the app, pick your printer, and print a PDF or diagnostic test page — without installing vendor driver packages, configuring PPD files, or running a host CUPS daemon.

![Imprint main window showing live printer status, ink levels, and capabilities](data/screenshots/main-window.png)

## Great for Immutable & Atomic Linux

Because Imprint bundles everything it needs in user space and communicates directly with network printers, you never have to layer printing packages with `rpm-ostree`, unlock your root filesystem, install `.deb`/`.rpm` vendor blobs, or worry about OS updates breaking your printer setup:

- **Fedora Atomic Desktops** — Silverblue, Kinoite, Sway Atomic
- **Universal Blue** — Bazzite, Bluefin, Aurora
- **SteamOS** — Steam Deck Desktop Mode
- **openSUSE Aeon & Kalpa**
- **Vanilla OS & NixOS** *(and works just as cleanly on Ubuntu, Debian, Arch, Fedora, and any distro with Flatpak)*

> **Compatible printers:** Works with nearly any modern Wi-Fi or Ethernet printer supporting **AirPrint**, **Mopria**, or **IPP Everywhere** (HP, Brother, Canon, Epson, Lexmark, Ricoh, Kyocera, and more). Automatic discovery uses local mDNS/Avahi, and if mDNS is unavailable (or your printer is on another subnet), you can connect directly by IP address or `ipp(s)://` URI.

## Install

Installs per-user with **no `sudo` or system configuration**, and updates automatically via Flathub, GNOME Software, KDE Discover, or `flatpak update`:

<a href="https://flathub.org/apps/io.github.marcomsousa.Imprint">
  <img width="240" alt="Get it on Flathub" src="https://flathub.org/api/badge?svg&locale=en"/>
</a>

```bash
flatpak install flathub io.github.marcomsousa.Imprint
flatpak run io.github.marcomsousa.Imprint
```

### Direct Signed Mirror (GitHub Releases / Pages)

If you prefer installing directly from the GPG-signed OSTree repository hosted on GitHub Pages (outside Flathub):

- **Graphical:** Download [`imprint.flatpakref`](https://github.com/marcomsousa/imprint/releases/latest/download/imprint.flatpakref) and open it with GNOME Software or KDE Discover.
- **Terminal:**
  ```bash
  flatpak install --user https://github.com/marcomsousa/imprint/releases/latest/download/imprint.flatpakref
  flatpak run io.github.marcomsousa.Imprint
  ```

## What You Can Do

![Imprint interactive PDF Print Preview with live IPP printer options](data/screenshots/print-preview.png)

- **Zero-setup discovery & saved printers:** Automatically finds IPP/IPPS printers on your local network (deduplicating IPv4/IPv6 and multi-interface advertisements), or lets you add any printer by IP address or URI — saved across restarts with Undo on removal.
- **Live ink, toner & printer health:** Inspect ink and toner levels, printer status, firmware details, and supported capabilities, or open your printer's web interface in one click.
- **Interactive PDF printing:** Open PDFs from the desktop file chooser, drag-and-drop, or "Open With Imprint" — including **password-protected PDFs** — with a live Print Preview (zoom, drag-to-pan, grayscale preview) and real printer options (copies, custom page ranges, odd/even page filtering, reverse order, pages per sheet 2-up/4-up, color/monochrome, duplex, paper size, paper tray, media type, borderless printing with hardware margin awareness, print quality, orientation, scaling, and up to 600 dpi).
- **Test Print & Identify Printer:** Print a built-in diagnostic test sheet to verify alignment, colors, and ink health, or trigger your printer's beep/display alert to identify the physical device.
- **Privacy-first sandbox & safe diagnostics:** Imprint never requests full home-directory access (`xdg-desktop-portal` opens only the PDFs you choose), and one-click **Export Diagnostics…** redacts local IPs, hostnames, and UUIDs before sharing bug reports.
- **Multilingual & keyboard-friendly:** Translated into English, Spanish, Portuguese, French, German, and Italian, with full keyboard shortcuts (`Ctrl+?`).

![Imprint driverless IPP capabilities in dark style](data/screenshots/ipp-capabilities.png)

## CLI Usage

Imprint also supports headless terminal commands for discovery, inspection, redacted bug-report diagnostics, and dry-run or direct printing inside the Flatpak sandbox:

```bash
flatpak run io.github.marcomsousa.Imprint --discover-cli
flatpak run io.github.marcomsousa.Imprint --probe 192.168.1.50
flatpak run io.github.marcomsousa.Imprint --diagnostics 192.168.1.50
flatpak run io.github.marcomsousa.Imprint --test-print 192.168.1.50 --dry-run
flatpak run io.github.marcomsousa.Imprint --print-pdf 192.168.1.50 /path/to/document.pdf --dry-run
```

`--print-pdf` also accepts layout and tray flags including `--media-source`, `--borderless`, `--nup <1|2|4>`, `--page-set <all|odd|even>`, and `--reverse` (run `--help` for the full list).

## How It Works

Imprint is built with **Rust**, **GTK4**, and **Libadwaita**, bundling **libcups 3.0** for direct DNS-SD/mDNS discovery and driverless IPP/IPPS printing (streaming `application/pdf`, PWG Raster, or Apple Raster URF), **Poppler** (`poppler-glib`) for PDF rendering and password unlocking, and **Cairo** for vector diagnostic test pages — without depending on a host CUPS daemon or legacy PPD drivers.

## Learn More

For a technical walkthrough of how Imprint discovers printers and prints over IPP/IPPS from a Flatpak sandbox without CUPS or vendor drivers, read the deep-dive: [Imprint, driverless network printing on Linux](https://www.gaap.dev/posts/imprint-linux-app/).

## Building from Source

Requires `org.flatpak.Builder`, `org.gnome.Platform//51`, `org.gnome.Sdk//51`, and `org.freedesktop.Sdk.Extension.rust-stable//26.08`:

```bash
flatpak run org.flatpak.Builder --user --install --force-clean builddir io.github.marcomsousa.Imprint.yml
flatpak run io.github.marcomsousa.Imprint
```

## Contributing, Changelog & License

- **Contributing:** Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines and development workflow.
- **Release history:** See [CHANGELOG.md](CHANGELOG.md).
- **License:** Licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE).

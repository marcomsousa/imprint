# Security Policy

## Supported Versions

Security fixes are provided for the latest stable release series:

| Version | Supported |
| ------- | --------- |
| `0.5.x` | Yes       |
| `< 0.5` | No        |

Please update to the latest release via `flatpak update` (or [GitHub Releases](https://github.com/marcomsousa/imprint/releases/latest)).

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Report suspected vulnerabilities privately using [GitHub Security Advisories](https://github.com/marcomsousa/imprint/security/advisories/new).

To help us investigate quickly, please include:

- Imprint version (e.g., `0.5.0`) and installation method (Flatpak or local build)
- Operating system / desktop environment and Flatpak runtime version
- Affected component (for example: `csrc/cups3_shim.c` IPP/DNS-SD shim, `csrc/pdf_shim.c` PDF renderer, Flatpak sandbox permissions, or `src/storage.rs` printer config storage)
- Clear reproduction steps or a minimal proof of concept
- Potential impact and any suggested remediation

## Response & Coordinated Disclosure

- **Acknowledgement:** We aim to acknowledge new reports within **72 hours**.
- **Triage & Fix:** We will assess severity, keep you informed as a fix is developed, and verify it against local tests (without touching third-party printers).
- **Disclosure:** Once a fixed release is published, we will coordinate publication of a security advisory crediting the reporter (if desired).

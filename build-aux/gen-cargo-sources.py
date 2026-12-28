#!/usr/bin/env python3
"""Generate Flatpak offline cargo-sources.json from Cargo.lock."""

import argparse
import json
import pathlib
import sys
import tomllib


def generate_cargo_sources_json(lock_bytes: bytes) -> str:
    """Return deterministic cargo-sources.json content for the given Cargo.lock bytes."""
    lock = tomllib.loads(lock_bytes.decode("utf-8"))

    sources = []
    for pkg in lock.get("package", []):
        name = pkg["name"]
        version = pkg["version"]
        source = pkg.get("source", "")
        checksum = pkg.get("checksum")

        if not source.startswith("registry+") or not checksum:
            continue

        vendor_dir = f"cargo/vendor/{name}-{version}"
        sources.append(
            {
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "sha256": checksum,
                "dest": vendor_dir,
            }
        )
        sources.append(
            {
                "type": "inline",
                "dest": vendor_dir,
                "dest-filename": ".cargo-checksum.json",
                "contents": json.dumps({"files": {}, "package": checksum}),
            }
        )

    cargo_config = (
        "[source.crates-io]\n"
        'replace-with = "vendored-sources"\n\n'
        "[source.vendored-sources]\n"
        'directory = "cargo/vendor"\n'
    )
    sources.append(
        {
            "type": "inline",
            "dest": ".cargo",
            "dest-filename": "config.toml",
            "contents": cargo_config,
        }
    )

    return json.dumps(sources, indent=2) + "\n"


def main() -> int:
    root = pathlib.Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(
        description="Generate Flatpak offline cargo-sources.json from Cargo.lock."
    )
    parser.add_argument(
        "--lock",
        type=pathlib.Path,
        default=root / "Cargo.lock",
        help="Path to Cargo.lock (default: repo Cargo.lock)",
    )
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=root / "build-aux" / "cargo-sources.json",
        help="Path to write cargo-sources.json (default: build-aux/cargo-sources.json)",
    )
    args = parser.parse_args()

    if not args.lock.exists():
        print(f"Error: {args.lock} not found", file=sys.stderr)
        return 1

    output_text = generate_cargo_sources_json(args.lock.read_bytes())
    sources = json.loads(output_text)

    args.output.write_text(output_text, encoding="utf-8")
    print(f"Wrote {len(sources)} source entries to {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

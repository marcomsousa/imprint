#!/usr/bin/env python3
"""Generate Flatpak offline cargo-sources.json from Cargo.lock."""

import json
import pathlib
import sys
import tomllib


def main() -> int:
    root = pathlib.Path(__file__).resolve().parent.parent
    lock_path = root / "Cargo.lock"
    out_path = root / "build-aux" / "cargo-sources.json"

    if not lock_path.exists():
        print(f"Error: {lock_path} not found", file=sys.stderr)
        return 1

    with lock_path.open("rb") as f:
        lock = tomllib.load(f)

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

    with out_path.open("w", encoding="utf-8") as f:
        json.dump(sources, f, indent=2)
        f.write("\n")

    print(f"Wrote {len(sources)} source entries to {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

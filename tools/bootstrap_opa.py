#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Explicit, checksum-pinned OPA setup. Verifiers call require_opa, never install."""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import tempfile
import urllib.request

PINS = json.loads(Path(__file__).with_name("opa-toolchain.json").read_text())


def asset():
    system = platform.system().lower()
    machine = {"aarch64": "arm64", "x86_64": "amd64"}.get(
        platform.machine(), platform.machine()
    )
    name = f"opa_{system}_{machine}_static"
    if name not in PINS["assets"]:
        raise RuntimeError(
            f'No pinned OPA {PINS["version"]} asset for {system}/{machine}; add an upstream-verified checksum before using this platform'
        )
    return PINS["assets"][name]


def engine_path():
    if os.environ.get("MELO_OPA"):
        return Path(os.environ["MELO_OPA"]).expanduser().resolve()
    cache = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache")))
    return cache / "melopresto" / "opa" / PINS["version"] / asset()["name"]


def require_opa():
    path = engine_path()
    if not path.is_file() or not os.access(path, os.X_OK):
        raise RuntimeError(
            f'Missing executable OPA {PINS["version"]}: {path}. One-time setup: python3 tools/bootstrap_opa.py --install (verification never downloads tools).'
        )
    if hashlib.sha256(path.read_bytes()).hexdigest() != asset()["sha256"]:
        raise RuntimeError(
            f'OPA checksum mismatch: {path}; expected the pinned {PINS["version"]} binary. Run python3 tools/bootstrap_opa.py --install, or correct MELO_OPA.'
        )
    return path


def install():
    selected = asset()
    path = engine_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        return require_opa()
    except RuntimeError:
        pass
    temporary = None
    try:
        with urllib.request.urlopen(
            selected["url"], timeout=60
        ) as response, tempfile.NamedTemporaryFile(
            dir=path.parent, delete=False
        ) as out:
            temporary = Path(out.name)
            while chunk := response.read(1024 * 1024):
                out.write(chunk)
        if hashlib.sha256(temporary.read_bytes()).hexdigest() != selected["sha256"]:
            raise RuntimeError(
                "Downloaded OPA checksum differs from the pinned official release; nothing installed"
            )
        temporary.chmod(0o755)
        os.replace(temporary, path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    return require_opa()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--install",
        action="store_true",
        help="explicitly permit download of the pinned release",
    )
    args = parser.parse_args()
    try:
        print(install() if args.install else require_opa())
    except (OSError, RuntimeError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()

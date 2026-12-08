#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build libmelopresto_synth_aap.so for Android so that its bytes do not depend on where the checkout is.

MeloPresto Jammer's package is checked against the build that was measured, byte for byte
(sdk/conformance/realtime-export/probe/probe_to_facts.py). Built in the ordinary way, the plug-in
library holds the checkout's folder twice over, so the same sources built in another folder gave
other bytes:

- the paths of source files in messages (panic locations) of the crates that lie outside the Cargo
  workspace's own folder (the plug-in crate, the session crate, MeloSinger and its support crate) and
  of the registry crates in Cargo's home; and
- Cargo's own per-crate hash, which goes into every symbol name and so into the order of the code:
  for a path crate outside the workspace's folder Cargo hashes the crate's absolute path.
  `--remap-path-prefix` changes the first and cannot change the second.

So this program, the one command that builds the library (MeloPresto Jammer's Gradle task
`buildMeloPrestoSynthAap` runs it, and so do `record-synth-build` and `restate-synth-digest`), builds
through one fixed path: it points the symbolic link ALIAS at this checkout, gives Cargo the
workspace's manifest by that path, and remaps the alias and Cargo's home in the paths rustc writes.
Two builds on one computer would move the link under each other, so the build holds a lock for as
long as it runs; a second build waits for it.

Usage: build_melopresto_synth_aap.py --out <folder for the libraries, one folder per ABI>
The environment gives ANDROID_NDK_HOME, and may give CARGO_TARGET_DIR and CARGO_HOME.
"""
import argparse
import fcntl
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The fixed path the sources are built through, the same in every checkout, and the lock beside it.
ALIAS = Path("/tmp/melopresto-synth-aap-src")
LOCK = Path("/tmp/melopresto-synth-aap-src.lock")
# What the alias and Cargo's home are written as in the library.
REMAPPED = {"alias": "/melopresto", "cargo_home": "/cargo"}
# The cargo-ndk command. It enables no feature (the plug-in crate's test-hooks feature is for its tests only).
NDK_TARGETS = ["-t", "armeabi-v7a", "-t", "arm64-v8a", "-P", "29"]
NDK_BUILD = ["--release", "-p", "melopresto-synth-aap", "--lib", "--locked", "--offline"]
# How the build is made independent of the checkout's folder, as the build record's toolchain block
# states it: a change here is a change of toolchain, and the plug-in is measured again.
PATH_INDEPENDENCE = {
    "built_through": str(ALIAS),
    "rustflags": [f"--remap-path-prefix=<alias>={REMAPPED['alias']}", f"--remap-path-prefix=<Cargo's home>={REMAPPED['cargo_home']}"],
}


def cargo_home(env):
    return Path(env.get("CARGO_HOME") or Path.home() / ".cargo")


def command(out, alias=ALIAS):
    """The cargo-ndk command, run in the workspace as the alias names it."""
    return ["cargo", "ndk", *NDK_TARGETS, "-o", str(out), "build", "--manifest-path", str(Path(alias) / "Libraries/melo/Cargo.toml"), *NDK_BUILD]


def environment(env, alias=ALIAS):
    """`env` with the flags that remap the alias and Cargo's home. CARGO_ENCODED_RUSTFLAGS comes before
    RUSTFLAGS and every configured flag, so no flag set elsewhere reaches this build."""
    flags = [f"--remap-path-prefix={alias}={REMAPPED['alias']}", f"--remap-path-prefix={cargo_home(env)}={REMAPPED['cargo_home']}"]
    out = {key: value for key, value in env.items() if key not in ("RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS")}
    out["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return out


def build(out, env=None, alias=ALIAS, lock=LOCK, root=ROOT):
    env = dict(os.environ if env is None else env)
    with open(lock, "w") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        try:
            if alias.is_symlink():
                alias.unlink()
            elif alias.exists():
                raise SystemExit(f"{alias} exists and is not this program's link; remove it")
            os.symlink(root, alias)
            subprocess.run(command(out, alias), cwd=alias / "Libraries/melo", env=environment(env, alias), check=True)
        finally:
            if alias.is_symlink():
                alias.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", required=True)
    build(Path(parser.parse_args().out).resolve())


if __name__ == "__main__":
    sys.exit(main())

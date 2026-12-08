#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The sources a Rust package of the Libraries/melo workspace is built from, and their digest.

A build task that runs `cargo` for one package must rebuild when any source
the package is built from changes: the package's own folder, the folder of
every local (path) crate in its dependency closure, and the workspace's
Cargo.toml and Cargo.lock. This program reads that closure from
`cargo metadata --offline` (normal and build dependencies; not
dev-dependencies, which the built library does not contain), so that a
dependency added to a Cargo.toml is an input without anyone listing it.
MeloPresto Jammer's Gradle build declares a cargo task's inputs from
`paths`, and the profile of MeloPresto Synth inside MeloPresto Jammer
records the `digest` of the plug-in's sources, which the conformance test
compares with the digest now: the same function makes both.

Usage:
  rust_source_closure.py paths  <package> [--extra <path> ...]   one path per line
  rust_source_closure.py digest <package> [--extra <path> ...]   SHA-256 of every source file
  rust_source_closure.py synth-digest                            the digest MeloPresto Synth's profile records
  rust_source_closure.py paths-json <package> ...                every package's paths, as one JSON object (one cargo metadata)
"""
import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "Libraries" / "melo"
# Only files Git tracks count, as inputs and in the digest: build output and local files never do.


def metadata(workspace=WORKSPACE):
    out = subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1"], cwd=workspace,
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


def closure(package, meta=None):
    """The folders of the local packages `package` is built from (itself first), sorted after it."""
    meta = meta or metadata()
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    start = [p["id"] for p in meta["packages"] if p["name"] == package]
    if len(start) != 1:
        raise SystemExit(f"{package} is not one package of the workspace")
    seen, todo = set(), list(start)
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            kinds = {kind["kind"] for kind in dep["dep_kinds"]}
            if kinds - {"dev"}:
                todo.append(dep["pkg"])
    local = [packages[pid] for pid in seen if packages[pid]["source"] is None]
    folders = sorted({Path(p["manifest_path"]).parent for p in local})
    own = Path(packages[start[0]]["manifest_path"]).parent
    return [own] + [folder for folder in folders if folder != own]


INCLUDE = re.compile(r"\binclude(?:_str|_bytes)?!\s*\(")
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')


def included_files(folders):
    """Every file a crate of `folders` compiles in with include_str!, include_bytes! or include!:
    (the source file, the path it names, resolved). The path is the macro's string literals joined
    (as concat! joins them), relative to CARGO_MANIFEST_DIR when env!("CARGO_MANIFEST_DIR") leads it,
    otherwise relative to the source file's folder, as the compiler reads it. Only sources a build of
    the library compiles are read (not a crate's own tests/ or benches/), and a path led by
    env!("OUT_DIR") is left out: the crate's build.rs writes that file while the crate is built, from
    sources that are in its folder."""
    found = []
    for folder in folders:
        for source in tracked(folder):
            if source.suffix != ".rs" or not built(source):
                continue
            text = source.read_text(errors="replace")
            for match in INCLUDE.finditer(text):
                depth, at = 1, match.end()
                while depth and at < len(text):
                    depth += {"(": 1, ")": -1}.get(text[at], 0)
                    at += 1
                body = text[match.end():at - 1]
                if re.search(r'env!\s*\(\s*"OUT_DIR"\s*\)', body):
                    continue
                literal = "".join(LITERAL.findall(re.sub(r'env!\s*\(\s*"[^"]*"\s*\)', "", body)))
                if not literal:
                    continue
                if "CARGO_MANIFEST_DIR" in body:
                    resolved = (Path(folder) / literal.lstrip("/")).resolve()
                else:
                    resolved = (source.parent / literal).resolve()
                found.append((source, literal, resolved))
    return found


def builds_melo_api(package, meta):
    """Whether melo-api (whose build.rs hashes every crate of the workspace) is built for `package`."""
    names = {p["id"]: p["name"] for p in meta["packages"]}
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    seen, todo = set(), [p["id"] for p in meta["packages"] if p["name"] == package]
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        todo.extend(dep["pkg"] for dep in nodes[pid]["deps"] if {k["kind"] for k in dep["dep_kinds"]} - {"dev"})
    return any(names[pid] == "melo-api" for pid in seen)


def workspace_root(folder):
    """Whether the crate in `folder` is the root of a Cargo workspace of its own (MeloSinger is)."""
    manifest = Path(folder) / "Cargo.toml"
    return manifest.is_file() and re.search(r"^\[workspace\]", manifest.read_text(), re.M) is not None


def sources_of(folder):
    """A closure folder as build inputs. A crate that is the root of its own Cargo workspace has that
    workspace's build output in the folder `target` beside its Cargo.toml (as Libraries/melo/target,
    which no closure reaches, is the main workspace's): such a folder is given as everything in it but
    `target` and the crate's own tests/ and benches/ (which no build of the library reads; see
    `built`), so that Cargo's output is neither a Gradle input nor an untracked file beside the
    sources. Every other entry of the folder, tracked or not, stays an input."""
    folder = Path(folder)
    if not workspace_root(folder):
        return [folder]
    return sorted(entry for entry in folder.iterdir()
                  if entry.name != "target" and entry.name not in NOT_BUILT and entry.name != FINDERS_FILE)


def paths(package, extra=(), meta=None):
    """Everything the build of `package` reads: its closure's folders, the workspace's Cargo.toml and
    Cargo.lock, the whole of Libraries/melo/crates when melo-api is built (its build.rs hashes every
    crate there, examples included, into MELO_KERNEL_SOURCE_SHA256), every file the closure compiles
    in (include_str!, include_bytes!, include!), and `extra`. A closure folder that is its own Cargo
    workspace is given entry by entry, without its build output (see `sources_of`)."""
    meta = meta or metadata()
    workspace = Path(meta.get("workspace_root", WORKSPACE))
    folders = closure(package, meta)
    out = [path for folder in folders for path in sources_of(folder)] + [workspace / "Cargo.toml", workspace / "Cargo.lock"]
    if builds_melo_api(package, meta):
        out.append(workspace / "crates")
    out += sorted({resolved for _, _, resolved in included_files(folders)})
    return out + [Path(p).resolve() for p in extra]


def tracked(root):
    """The files under `root` that Git tracks (the same set in every checkout), in path order."""
    root = Path(root).resolve()
    if not root.is_relative_to(ROOT):
        raise SystemExit(f"{root} is outside the repository; a build input must be tracked in it")
    listed = subprocess.run(["git", "ls-files", "-z", "--", str(root)], cwd=ROOT, capture_output=True, check=True).stdout
    return sorted(ROOT / name for name in listed.decode().split("\0") if name)


# A crate's own tests and benchmarks are not built into its library (and melo-api's build.rs, which
# hashes each crate's Cargo.toml, build.rs, src and examples, does not read them).
NOT_BUILT = {"tests", "benches"}


def built(path):
    """Whether `path` can be read by a build: not inside a crate's own tests/ or benches/."""
    for parent in path.parents:
        if parent.name in NOT_BUILT and (parent.parent / "Cargo.toml").is_file():
            return False
        if parent == ROOT:
            break
    return True


# Finder's own record of how a folder's window is shown, which macOS writes into any folder opened in
# Finder (and which .gitignore leaves untracked). A file of exactly this name is neither an untracked
# source nor a build input, because nothing that builds or generates a part reads it: every reader
# takes files by name or ending (melo-api's build.rs: Cargo.toml, Cargo.lock, build.rs and the .rs and
# .toml files of src and examples; melo_synth_library: files ending .temperament.json, .body.json and
# .melosound; the receiver-profile readers: files ending .json; MeloSinger's build.rs:
# assets/catalogue.tsv; rustc and include_bytes!: the files the sources name; the synth-plugin
# module's sources: a manifest and .java files). No other name is left out: `.ds_store`, `._.DS_Store`
# and `.DS_Store~` are refused as any stray file is.
FINDERS_FILE = ".DS_Store"


def untracked(root):
    """Every file under `root` that Git does not track, ignored or not, whatever its extension, that a
    build or a generator could read (so not inside a crate's own tests/ or benches/). Which ignored
    files a build or a generator reads cannot be decided cheaply (melo_synth_library reads any file
    of Sounds/library/bodies ending .body.json, an AppleDouble ._x.body.json among them), so none is
    allowed: what that costs is that a stray editor swap file or backup under a closure folder must
    be removed before the digest is taken. One name is left out, `.DS_Store` exactly (see
    FINDERS_FILE)."""
    root = Path(root).resolve()
    if not root.is_relative_to(ROOT):
        raise SystemExit(f"{root} is outside the repository; a build input must be tracked in it")
    out = subprocess.run(["git", "ls-files", "-z", "--others", "--", str(root)], cwd=ROOT,
                         capture_output=True, check=True).stdout
    return sorted(path for path in (ROOT / name for name in out.decode().split("\0") if name)
                  if (path.is_file() or path.is_symlink()) and built(path) and path.name != FINDERS_FILE)


def symlinked(path):
    """Whether `path`, or a folder between it and the repository root, is a symbolic link. The digest
    refuses them rather than follow one: a link's target can lie outside the files Git tracks."""
    path = Path(path)
    while path != ROOT and path.is_relative_to(ROOT):
        if path.is_symlink():
            return True
        path = path.parent
    return False


def files(roots, refuse_untracked=False):
    """The tracked files under `roots` a build can read, in path order. With `refuse_untracked`, the
    digest's checks: a file under a folder root that Git does not track (ignored or not, any
    extension), a file root Git does not track (an include_str! target among them), and any symbolic
    link among them are refused, since the digest is taken over the working tree's bytes of every
    file a build or a generator reads, and a file it would leave out cannot stand beside the ones it
    hashes."""
    out = set()
    stray, links = [], []
    for root in roots:
        root = Path(root)
        # A folder root's files under a crate's own tests/ or benches/ are not built; a file root is
        # read by the build wherever it lies (an include_str! of a test fixture).
        listed = [path for path in tracked(root) if (path.is_file() or path.is_symlink()) and (built(path) or not root.is_dir())]
        out.update(listed)
        if not refuse_untracked:
            continue
        links += [path for path in [root, *listed] if symlinked(path)]
        if root.is_dir():
            stray += untracked(root)
        elif not listed:
            stray.append(root.resolve() if root.resolve().is_relative_to(ROOT) else root)
    if stray:
        raise SystemExit("files a build or a generator could read are not tracked by Git, so the source digest would leave "
                         "them out; add them to Git or remove them:\n  "
                         + "\n  ".join(str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path) for path in sorted(set(stray))))
    if links:
        raise SystemExit("the sources hold symbolic links, which the source digest does not follow:\n  "
                         + "\n  ".join(str(path.relative_to(ROOT)) for path in sorted(set(links))))
    return sorted(out)


def digest(package, extra=(), meta=None):
    """SHA-256 over every tracked source file's path (relative to the repository, with "/") and its
    bytes as they are in the working tree, CRLF read as LF, in path order: the same in every checkout
    of the same sources. Refuses when a file the build could compile is not tracked."""
    sha = hashlib.sha256()
    for path in files(paths(package, extra, meta), refuse_untracked=True):
        resolved = path.resolve()
        if resolved != path.absolute():
            raise SystemExit(f"{path} is reached through a symbolic link, which the source digest does not follow")
        if not resolved.is_relative_to(ROOT):
            raise SystemExit(f"{resolved} is outside the repository; a build input must be tracked in it")
        sha.update(resolved.relative_to(ROOT).as_posix().encode() + b"\0")
        sha.update(hashlib.sha256(resolved.read_bytes().replace(b"\r\n", b"\n")).digest())
    return sha.hexdigest()


# What MeloPresto Synth inside MeloPresto Jammer is built from besides its crate's closure: the
# MeloPresto Sound library it reads and the module that declares and builds it in the package.
SYNTH_PACKAGE = "melopresto-synth-aap"
SYNTH_EXTRA = (ROOT / "Sounds" / "library", ROOT / "sdk/examples/melopresto-jammer-kotlin/synth-plugin/src",
               ROOT / "sdk/examples/melopresto-jammer-kotlin/synth-plugin/build.gradle.kts",
               # The one program that builds the library (it decides the paths the library is built through).
               ROOT / "tools/build_melopresto_synth_aap.py")


def synth_digest(meta=None):
    """The digest of every source MeloPresto Synth's plug-in in MeloPresto Jammer is built from."""
    return digest(SYNTH_PACKAGE, SYNTH_EXTRA, meta)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["paths", "digest", "synth-digest", "paths-json"])
    parser.add_argument("package", nargs="*")
    parser.add_argument("--extra", action="append", default=[])
    arguments = parser.parse_args()
    if arguments.command == "synth-digest":
        print(synth_digest())
    elif arguments.command == "paths-json":
        meta = metadata()
        print(json.dumps({package: [str(path) for path in paths(package, (), meta)] for package in arguments.package}))
    elif arguments.command == "paths":
        print("\n".join(str(path) for path in paths(arguments.package[0], arguments.extra)))
    else:
        print(digest(arguments.package[0], arguments.extra))


if __name__ == "__main__":
    sys.exit(main())

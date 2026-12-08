# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The one connection from this package to the Kernel's chord-naming functions.

The chord-naming rules live in the Kernel crate `melo-chord` and are reached
through `melo-api`. This module starts ONE child process of the `melo-api`
example program `chord_name` the first time a request is made and keeps it
for the life of the Python process: one JSON request per line in, one reply
per line out (see `Libraries/melo/crates/melo-api/examples/chord_name.rs`).

Build the program once from `Libraries/melo/`:

    cargo build --release -p melo-api --example chord_name

`MELO_CHORD_NAME_PROGRAM` names another build of the same program.
"""

from __future__ import annotations

import atexit
import hashlib
import json
import os
import subprocess
import threading
from pathlib import Path
from typing import Any, Dict, Optional

REPOSITORY = Path(__file__).resolve().parents[2]
PROGRAM = REPOSITORY / "Libraries" / "melo" / "target" / "release" / "examples" / "chord_name"
BUILD_COMMAND = "cargo build --release -p melo-api --example chord_name"

#: The note-label pack chord names are read and written in.
PACK = "melo-canonical-solfa"


class KernelUnavailable(RuntimeError):
    """The Kernel's `chord_name` program is not built or stopped answering."""


class KernelRefusal(ValueError):
    """`melo-api` refused a request: its error code, fields and sentence."""

    def __init__(self, refusal: Dict[str, Any]):
        self.code: str = refusal.get("code", "")
        self.fields: Dict[str, Any] = refusal.get("fields") or {}
        self.message: str = refusal.get("message", "")
        super().__init__(f"{self.code}: {self.message}")


def program_path() -> Path:
    override = os.environ.get("MELO_CHORD_NAME_PROGRAM")
    return Path(override) if override else PROGRAM


def source_sha256() -> str:
    """Digest the same workspace source inputs embedded by melo-api/build.rs."""
    root = REPOSITORY / 'Libraries' / 'melo'
    files = [root / 'Cargo.toml', root / 'Cargo.lock']
    for package in (root / 'crates').iterdir():
        if not package.is_dir():
            continue
        for name in ('Cargo.toml', 'build.rs', 'src', 'examples'):
            path = package / name
            if path.is_dir():
                files.extend(p for p in path.rglob('*') if p.is_file() and p.suffix in {'.rs', '.toml'})
            elif path.is_file():
                files.append(path)
    digest = hashlib.sha256()
    for path in sorted(files, key=lambda p: p.relative_to(root).as_posix()):
        digest.update(path.relative_to(root).as_posix().encode() + b'\0')
        digest.update(path.read_bytes() + b'\0')
    return digest.hexdigest()


class _Connection:
    def __init__(self) -> None:
        self._process: Optional[subprocess.Popen] = None
        self._lock = threading.Lock()

    def _start(self) -> subprocess.Popen:
        program = program_path()
        if not program.is_file():
            raise KernelUnavailable(
                f"the Kernel's chord_name program is not built at {program}; "
                f"build it once from {REPOSITORY / 'Libraries' / 'melo'} with: {BUILD_COMMAND}"
            )
        process = subprocess.Popen(
            [str(program), "--pack", PACK],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        process.stdin.write('{"request":"provenance"}\n')
        process.stdin.flush()
        answer = json.loads(process.stdout.readline())
        if answer.get('reply', {}).get('kernel_source_sha256') != source_sha256():
            process.stdin.close()
            process.wait(timeout=5)
            raise KernelUnavailable(f"the Kernel's chord_name program does not match current source; "
                                    f"rebuild from {REPOSITORY / 'Libraries' / 'melo'} with: {BUILD_COMMAND}")
        atexit.register(self.close)
        return process

    def ask(self, request: Dict[str, Any]) -> Dict[str, Any]:
        line = json.dumps(request, ensure_ascii=False, separators=(",", ":"))
        with self._lock:
            if self._process is None or self._process.poll() is not None:
                self._process = self._start()
            process = self._process
            try:
                process.stdin.write(line + "\n")
                process.stdin.flush()
                answer = process.stdout.readline()
            except (BrokenPipeError, OSError) as error:
                self._process = None
                raise KernelUnavailable(f"the Kernel's chord_name program stopped: {error}") from error
            if not answer:
                self._process = None
                raise KernelUnavailable("the Kernel's chord_name program stopped without replying")
        return json.loads(answer)

    def close(self) -> None:
        process, self._process = self._process, None
        if process is not None and process.poll() is None:
            try:
                process.stdin.close()
                process.wait(timeout=5)
            except (OSError, subprocess.TimeoutExpired):
                process.kill()


_CONNECTION = _Connection()


def ask(kind: str, **fields: Any) -> Any:
    """Send one request to the Kernel; return its reply or raise `KernelRefusal`."""
    answer = _CONNECTION.ask({"request": kind, **fields})
    if "refused" in answer:
        raise KernelRefusal(answer["refused"])
    if "reply" not in answer:
        raise KernelUnavailable(f"the Kernel's chord_name program did not understand {kind!r}: {answer}")
    return answer["reply"]

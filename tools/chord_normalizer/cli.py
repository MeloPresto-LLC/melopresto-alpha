#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Command-line entry point: one corpus record in, one result record out.

Reads JSON Lines and writes JSON Lines, one record per line, so that a corpus
adapter can stream a few hundred thousand tokens through without holding them
in memory.

Input fields read, all others passed through untouched:

    mode                 "Do-mode" .. "Ti-mode"                   required
    notes_nGen           list of integers on the generator axis   required
    bass_nGen            integer or null                          optional
    analytical_root_nGen integer or null, the analytical root       optional
    analytical_root_sounded boolean; false emits leading `!`        optional
    application_base_nGen integer or null; emits `Rr@` when it
                         differs from the analytical root           optional
    shape_root           "Do" .. "Ti" or null                     optional
    borrowed_from_mode   "Do-mode" .. "Ti-mode" or null           optional
    out_of_scope_reason  "linear-sonority" | "voicing-as-identity" optional

Output fields added:

    melo_result          "Named" | "DocumentedUnknown" | "InsufficientInterpretation" |
                         "OutOfScope" | "Unparseable"
    melo_identity        the name without its bass suffix, or null
    melo_full            the name with its bass suffix, or null
    candidates           the shape roots a source could state, when a rule chose
                         the shape root or the result is DocumentedUnknown
    shape_root_from      where a Named result's shape root came from
    analytical_root_from where the analytical root of a Named or DocumentedUnknown result came from
    folds                notes folded by twelve at ingestion
    detail               the reason or the diagnosis, when there is one

Usage:

    python3 -m tools.chord_normalizer --input tokens.jsonl --output named.jsonl
    python3 tools/chord_normalizer/cli.py --input tokens.jsonl --output named.jsonl
    cat tokens.jsonl | python3 tools/chord_normalizer/cli.py
"""

from __future__ import annotations

import argparse
import collections
import contextlib
import json
import pathlib
import sys
from typing import Dict, Iterable, Iterator, Optional, TextIO

if __package__ in (None, ""):  # pragma: no cover - direct-script invocation
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
    from chord_normalizer import normalize as normalize_module
    from chord_normalizer.normalize import ChordInput, FunctionalStatement
else:
    from . import normalize as normalize_module
    from .normalize import ChordInput, FunctionalStatement


class _NonstandardJsonConstant(ValueError):
    """Signal a JavaScript numeric constant that strict JSON excludes."""


class _DuplicateJsonKey(ValueError):
    """Signal an ambiguous object whose repeated key would be overwritten."""


def _reject_nonstandard_json_constant(constant: str) -> object:
    raise _NonstandardJsonConstant(f"non-standard constant {constant}")


def _reject_duplicate_json_keys(
    pairs: Iterable[tuple[str, object]],
) -> Dict[str, object]:
    record: Dict[str, object] = {}
    for key, value in pairs:
        if key in record:
            raise _DuplicateJsonKey(f"duplicate object key {key!r}")
        record[key] = value
    return record


def record_to_input(record: Dict[str, object]) -> ChordInput:
    """Read one corpus record into a `ChordInput`."""
    if "tonic_nGen" in record:
        raise ValueError(
            "tonic_nGen is TiMS source evidence, not native MeloPresto chord input; "
            "translate it through chord_normalizer.adapter first"
        )
    function: Optional[FunctionalStatement] = None
    shape_root = record.get("shape_root")
    borrowed = record.get("borrowed_from_mode")
    if shape_root is not None or borrowed is not None:
        function = FunctionalStatement(shape_root=shape_root, borrowed_from_mode=borrowed)
    return ChordInput(
        notes_ngen=record.get("notes_nGen") or [],
        mode=record.get("mode"),
        bass_ngen=record.get("bass_nGen"),
        analytical_root_ngen=record.get("analytical_root_nGen"),
        analytical_root_sounded=record.get("analytical_root_sounded", True),
        application_base_ngen=record.get("application_base_nGen"),
        function=function,
        out_of_scope_reason=record.get("out_of_scope_reason"),
    )


def normalize_record(record: Dict[str, object]) -> Dict[str, object]:
    """Return `record` with the normalizer's fields added."""
    output = dict(record)
    try:
        chord_input = record_to_input(record)
    except Exception as exc:  # a malformed record is a result, not a crash
        output.update(_unparseable_fields(f"{type(exc).__name__}: {exc}"))
        return output
    result = normalize_module.normalize(chord_input)
    output.update(normalize_module.result_to_fields(result))
    return output


def run(lines: Iterable[str]) -> Iterator[Dict[str, object]]:
    """Normalize a stream of JSON Lines records."""
    for number, line in enumerate(lines, start=1):
        text = line.strip()
        if not text:
            continue
        try:
            record = json.loads(
                text,
                parse_constant=_reject_nonstandard_json_constant,
                object_pairs_hook=_reject_duplicate_json_keys,
            )
        except (
            json.JSONDecodeError,
            _DuplicateJsonKey,
            _NonstandardJsonConstant,
        ) as exc:
            yield _unparseable_fields(f"line {number} is not JSON: {exc}")
            continue
        if not isinstance(record, dict):
            kind = _json_value_kind(record)
            article = "JSON " if kind == "null" else "a JSON "
            yield _unparseable_fields(
                f"line {number} is {article}{kind}; expected an object"
            )
            continue
        yield normalize_record(record)


def _unparseable_fields(detail: str) -> Dict[str, object]:
    """Return the complete typed fields for an unparseable input."""
    return {
        "melo_result": "Unparseable",
        "melo_identity": None,
        "melo_full": None,
        "candidates": [],
        "folds": 0,
        "detail": detail,
    }


def _json_value_kind(value: object) -> str:
    """Name a non-object JSON value in input-facing language."""
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, list):
        return "array"
    if isinstance(value, str):
        return "string"
    return "number"


def _paths_name_same_file(left: pathlib.Path, right: pathlib.Path) -> bool:
    """Return whether two paths would make one stream overwrite the other."""
    try:
        return left.samefile(right)
    except OSError:
        return left.resolve() == right.resolve()


def summarize(records: Iterable[Dict[str, object]]) -> Dict[str, int]:
    """Count results by kind, plus the total folds."""
    counts: Dict[str, int] = collections.Counter()
    for record in records:
        _count_record(counts, record)
    counts.setdefault("folds", 0)
    return dict(counts)


def _count_record(
    counts: Dict[str, int],
    record: Dict[str, object],
) -> None:
    """Add one record to a summary without retaining the record."""
    counts[str(record.get("melo_result"))] += 1
    counts["folds"] = counts.get("folds", 0) + int(record.get("folds") or 0)


def _emit_records(
    source: Iterable[str],
    sink: TextIO,
    *,
    with_summary: bool,
) -> Dict[str, int]:
    """Write one normalized record at a time and return optional counters."""
    counts: Dict[str, int] = collections.Counter()
    for record in run(source):
        sink.write(json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n")
        if with_summary:
            _count_record(counts, record)
    if with_summary:
        counts.setdefault("folds", 0)
    return dict(counts)


def _open_text_stream(
    stack: contextlib.ExitStack,
    path: Optional[pathlib.Path],
    fallback: TextIO,
    *,
    mode: str,
    label: str,
    parser: argparse.ArgumentParser,
) -> TextIO:
    """Open an owned UTF-8 stream or return its standard-stream fallback."""
    if path is None:
        return fallback
    try:
        return stack.enter_context(path.open(mode, encoding="utf-8"))
    except OSError as exc:
        parser.error(f"cannot open {label} {path}: {exc}")


def _broken_pipe_exit(sink: TextIO) -> int:
    """Suppress interpreter-shutdown noise after a closed stdout pipe."""
    if sink is sys.stdout:
        try:
            sink.close()
        except BrokenPipeError:
            pass
    return 1


def _stream_error_exit(program_name: str, error: OSError | ValueError) -> int:
    """Report an operating-system stream failure without exposing a traceback."""
    try:
        print(f"{program_name}: error: stream I/O failed: {error}", file=sys.stderr)
    except (OSError, ValueError):
        pass
    return 1


def _is_closed_stream_error(error: ValueError) -> bool:
    """Return whether `ValueError` describes an unusable closed stream."""
    detail = str(error).lower()
    return "closed file" in detail or "closed stream" in detail


def _input_encoding_exit(program_name: str, error: UnicodeDecodeError) -> int:
    """Report undecodable input bytes without exposing a traceback."""
    try:
        print(
            f"{program_name}: error: input is not valid UTF-8: {error}",
            file=sys.stderr,
        )
    except (OSError, ValueError):
        pass
    return 1


def _output_encoding_exit(program_name: str, error: UnicodeEncodeError) -> int:
    """Report an output encoding mismatch without exposing a traceback."""
    try:
        print(
            f"{program_name}: error: output cannot encode Unicode: {error}",
            file=sys.stderr,
        )
    except (OSError, UnicodeEncodeError, ValueError):
        pass
    return 1


def main(
    argv: Optional[Iterable[str]] = None,
    *,
    prog: Optional[str] = None,
) -> int:
    parser = argparse.ArgumentParser(prog=prog, description=__doc__.splitlines()[0])
    parser.add_argument("--input", type=pathlib.Path, default=None, help="JSON Lines input; default stdin")
    parser.add_argument("--output", type=pathlib.Path, default=None, help="JSON Lines output; default stdout")
    parser.add_argument("--summary", action="store_true", help="write a count of results to stderr")
    args = parser.parse_args(list(argv) if argv is not None else None)

    if args.input and args.output and _paths_name_same_file(args.input, args.output):
        parser.error("--input and --output must be different files")

    sink = sys.stdout
    try:
        with contextlib.ExitStack() as stack:
            source = _open_text_stream(
                stack,
                args.input,
                sys.stdin,
                mode="r",
                label="input",
                parser=parser,
            )
            sink = _open_text_stream(
                stack,
                args.output,
                sys.stdout,
                mode="w",
                label="output",
                parser=parser,
            )
            summary = _emit_records(source, sink, with_summary=args.summary)
        if args.summary:
            print(json.dumps(summary, sort_keys=True), file=sys.stderr)
    except BrokenPipeError:
        return _broken_pipe_exit(sink)
    except UnicodeEncodeError as exc:
        return _output_encoding_exit(parser.prog, exc)
    except UnicodeDecodeError as exc:
        return _input_encoding_exit(parser.prog, exc)
    except OSError as exc:
        return _stream_error_exit(parser.prog, exc)
    except ValueError as exc:
        if _is_closed_stream_error(exc):
            return _stream_error_exit(parser.prog, exc)
        raise
    return 0


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())

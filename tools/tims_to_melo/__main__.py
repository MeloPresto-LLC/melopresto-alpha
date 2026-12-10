#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The TiMS-to-MeloPresto command line: one tool, one subcommand per stage.

    python3 -m tools.tims_to_melo evidence  ...   derive the tonal-event evidence
    python3 -m tools.tims_to_melo convert   ...   name every chord in a corpus
    python3 -m tools.tims_to_melo dispose   ...   explain one chord, rule by rule
    python3 -m tools.tims_to_melo parity    ...   check the two agree

For a DCML-format corpus, supply your own source files:

    python3 -m tools.tims_to_melo evidence \\
        --source-root <corpus> --output <evidence.json> \\
        --summary-output <evidence-summary.json>

    python3 -m tools.tims_to_melo convert \\
        --source-root <corpus> --authority-root <output directory> \\
        --summary-output <conversion-summary.json> \\
        --tonal-event-evidence <evidence.json>

Adjudications are optional. Supply --adjudications only if you have an
applicable decisions JSON file. No such file or research corpus is bundled.

`convert` and `dispose` are two views of one pipeline rather than two
implementations of it: both call `naming_pipeline.name_chord`, which applies
every chord-naming rule in order. `convert` runs it over a corpus and writes the
canonical records; `dispose` runs it over one chord and reports which rule
answered. `parity` exists to prove that claim rather than assert it.

Each subcommand delegates to the module that owns its stage, so this file adds a
front door and no behaviour. The module entry points still work, because the
reports and the progress ledger cite them by name and the record has to stay
reproducible; they say they are deprecated and name the subcommand to use.
"""

from __future__ import annotations

import argparse
import json
import sys
from typing import Any, Callable, Sequence

from tools.tims_to_melo import (
    convert_dcml,
    convert_hooktheory,
    convert_jht,
    convert_rock,
    dispose,
    dispose_parity,
    tonal_event_evidence,
)


CONVERT_FORMATS: dict[str, Callable[[list[str]], int]] = {
    "dcml": convert_dcml.main,
    "rock": convert_rock.main,
    "jht": convert_jht.main,
    "hooktheory": convert_hooktheory.main,
}


def _convert_parser(*, add_help: bool) -> argparse.ArgumentParser:
    """Build the format-selector boundary shared by help and dispatch."""
    parser = argparse.ArgumentParser(
        prog="python3 -m tools.tims_to_melo convert",
        description="Convert a supported corpus into MeloPresto chord records.",
        epilog=(
            "Pass --format FORMAT --help for that format's source and output options."
        ),
        add_help=add_help,
        allow_abbrev=False,
    )
    parser.add_argument(
        "--format",
        metavar="FORMAT",
        choices=tuple(CONVERT_FORMATS),
        help=(
            f"input corpus format: {', '.join(CONVERT_FORMATS)} "
            "(default: dcml)"
        ),
    )
    return parser


def _convert_usage() -> int:
    """List formats without claiming one format's options are universal."""
    parser = _convert_parser(add_help=True)
    parser.print_help()
    return 0


def _convert_entry(arguments: list[str]) -> int:
    """Parse the format selector before delegating all other arguments."""
    arguments = list(arguments)
    if arguments in (["-h"], ["--help"]):
        return _convert_usage()
    parser = _convert_parser(add_help=False)
    selectors = [
        argument
        for argument in arguments
        if argument == "--format" or argument.startswith("--format=")
    ]
    if len(selectors) > 1:
        parser.error("--format may be specified only once")
    for argument in arguments:
        if (
            argument.startswith("--")
            and argument != "--format"
            and len(argument) > 2
            and "--format".startswith(argument)
        ):
            parser.error(f"unrecognized arguments: {argument}")
    parsed, arguments = parser.parse_known_args(arguments)
    format_name = parsed.format or "dcml"
    program_name = "python3 -m tools.tims_to_melo convert"
    if parsed.format:
        program_name += f" --format {format_name}"
    return _call_with_program_name(
        CONVERT_FORMATS[format_name],
        arguments,
        program_name,
    )


def _call_with_program_name(
    entry: Callable[[list[str]], int],
    arguments: list[str],
    program_name: str,
) -> int:
    """Delegate while giving argparse the supported front-door name."""
    original = sys.argv[0]
    try:
        sys.argv[0] = program_name
        try:
            return int(entry(arguments) or 0)
        except UnicodeDecodeError:
            sys.stderr.write(f"{program_name}: input is not valid UTF-8\n")
            return 1
        except json.JSONDecodeError:
            sys.stderr.write(f"{program_name}: input is not valid JSON\n")
            return 1
    finally:
        sys.argv[0] = original


#: The stages of the work, in the order someone doing it would run them.
SUBCOMMANDS: dict[str, dict[str, Any]] = {
    "evidence": {
        "entry": tonal_event_evidence.main,
        "help": (
            "derive the tonal-event evidence from an ms3/DCML corpus: which "
            "regions persist and which applied targets nest inside them"
        ),
    },
    "convert": {
        "entry": _convert_entry,
        "help": (
            "name every chord in a supported corpus and write the canonical "
            "works, regions and chord-token records"
        ),
    },
    "dispose": {
        "entry": dispose.main,
        "help": (
            "run one chord at a time through the same pipeline and report which "
            "rule named it, on what evidence, or which condition it failed"
        ),
    },
    "parity": {
        "entry": dispose_parity.main,
        "help": "check that `dispose` and `convert` agree, chord for chord",
    },
}

DEPRECATION = (
    "warning: `python3 -m tools.tims_to_melo.{module}` is deprecated; "
    "use `python3 -m tools.tims_to_melo {subcommand}` instead. The old entry "
    "point still works so that recorded reproduction commands keep running.\n"
)


def deprecated_entry_point(module: str, subcommand: str) -> None:
    """Say, on stderr, that a module was invoked directly."""
    sys.stderr.write(DEPRECATION.format(module=module, subcommand=subcommand))


def _usage(parser: argparse.ArgumentParser) -> int:
    parser.print_help()
    return 2


def main(argv: Sequence[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    parser = argparse.ArgumentParser(
        prog="python3 -m tools.tims_to_melo",
        description=__doc__.splitlines()[0],
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="\n".join(
            f"  {name:9s} {spec['help']}" for name, spec in SUBCOMMANDS.items()
        ),
    )
    parser.add_argument(
        "subcommand",
        nargs="?",
        choices=list(SUBCOMMANDS),
        help="the stage to run",
    )
    parser.add_argument(
        "arguments",
        nargs=argparse.REMAINDER,
        help="arguments for that stage; pass --help to it for its own usage",
    )
    parsed = parser.parse_args(argv)
    if parsed.subcommand is None:
        return _usage(parser)
    entry: Callable[[list[str]], int] = SUBCOMMANDS[parsed.subcommand]["entry"]
    return _call_with_program_name(
        entry,
        list(parsed.arguments),
        f"python3 -m tools.tims_to_melo {parsed.subcommand}",
    )


if __name__ == "__main__":
    raise SystemExit(main())

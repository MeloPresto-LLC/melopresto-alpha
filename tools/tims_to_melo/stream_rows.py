# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Bounded-memory reading and atomic writing of canonical row partitions."""
import json
from pathlib import Path
import re


def rows(path: Path):
    decoder = json.JSONDecoder()
    with path.open(encoding='utf-8') as handle:
        buffer = handle.read(65536)
        match = re.search(r'"rows"\s*:\s*\[', buffer)
        if match is None:
            raise ValueError('canonical partition has no leading rows array')
        prefix = buffer[:match.end()]
        buffer = buffer[match.end():]
        while True:
            buffer = buffer.lstrip()
            if buffer.startswith(','):
                buffer = buffer[1:].lstrip()
            if buffer.startswith(']'):
                metadata = json.loads(prefix + buffer + handle.read())
                if set(metadata) != {"rows", "schema_version"} or metadata["schema_version"] != "melo-tims-to-melo/v1":
                    raise ValueError("unsupported canonical partition metadata")
                return
            try:
                row, end = decoder.raw_decode(buffer)
            except json.JSONDecodeError:
                more = handle.read(65536)
                if not more:
                    raise ValueError('truncated canonical partition')
                buffer += more
                continue
            yield row
            buffer = buffer[end:]


def write(path: Path, values):
    from tools.tims_to_melo.canonical_records import PARTITION_SCHEMA_VERSION
    temporary = path.with_suffix(path.suffix + '.tmp')
    path.parent.mkdir(parents=True, exist_ok=True)
    with temporary.open('w', encoding='utf-8') as handle:
        handle.write('{"rows":[')
        first = True
        for row in values:
            if not first:
                handle.write(',')
            first = False
            json.dump(row, handle, ensure_ascii=False, sort_keys=True, separators=(',', ':'))
        handle.write('],"schema_version":' + json.dumps(PARTITION_SCHEMA_VERSION) + '}\n')
    temporary.replace(path)

# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Shared canonical-record writing mechanics."""

from __future__ import annotations

import hashlib
import json
import sqlite3
from contextlib import closing
from itertools import chain
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any, Iterable, Mapping

from tools.chord_normalizer import tables
from tools.chord_normalizer.construct import fold_notes, fold_to_scope


#: The schema every canonical partition file declares.
PARTITION_SCHEMA_VERSION = "melo-tims-to-melo/v1"

#: The rights notice a created partition file carries beside it.
PARTITION_LICENCE = (
    "SPDX-FileCopyrightText: 2026 Jim Plamondon\n"
    "SPDX-License-Identifier: Apache-2.0\n"
)

PARTITION_FILENAMES = ("works.json", "regions.json", "chord-tokens.json")


def summary_overwrites_authority_partition(
    summary_output: Path,
    authority_root: Path,
) -> bool:
    """Return whether a summary path aliases a canonical partition output."""
    for filename in PARTITION_FILENAMES:
        partition = authority_root / "data" / filename
        try:
            if summary_output.samefile(partition):
                return True
        except OSError:
            if summary_output.resolve() == partition.resolve():
                return True
    return False


def summary_overwrites_source_data(
    summary_output: Path,
    source: Path,
    *,
    source_is_directory: bool,
) -> bool:
    """Return whether a summary path aliases source data."""
    try:
        if summary_output.samefile(source):
            return True
    except OSError:
        pass
    summary_path = summary_output.resolve()
    source_path = source.resolve()
    return summary_path == source_path or (
        source_is_directory and source_path in summary_path.parents
    )


def authority_overwrites_source_data(
    authority_root: Path,
    source: Path,
    *,
    source_is_directory: bool,
) -> bool:
    """Return whether canonical authority outputs alias source data."""
    source_path = source.resolve()
    if source_is_directory:
        authority_path = authority_root.resolve()
        return authority_path == source_path or source_path in authority_path.parents
    for filename in PARTITION_FILENAMES:
        partition = authority_root / "data" / filename
        try:
            if partition.samefile(source):
                return True
        except OSError:
            pass
        if partition.resolve() == source_path:
            return True
    return False


def emit_summary_report(summary: Mapping[str, Any]) -> int:
    """Write a converter report, containing a closed downstream pipe."""
    try:
        print(json.dumps(summary, indent=2, sort_keys=True))
    except BrokenPipeError:
        return 1
    return 0


def _normalizer_fields(result: Mapping[str, Any]) -> dict[str, Any]:
    kind = str(result["kind"])
    return {
        "canonical_melo_identity": (
            result.get("identity") if kind == "Named" else result.get("name") if kind == "DocumentedUnknown" else None
        ),
        "canonical_melo_name": result.get("name") if kind in ("Named", "DocumentedUnknown") else None,
        "normalizer_result": kind,
        "ambiguity_dimension": (
            result.get("field")
            if kind == "InsufficientInterpretation"
            else "shape_root"
            if kind == "DocumentedUnknown"
            else "note_field"
            if kind == "Unparseable"
            and result.get("detail")
            == "legacy-source-field-crossing-changes-lattice-intervals"
            else None
        ),
        "candidates": list(result.get("candidates", ())),
        "folds": int(result.get("folds", 0)),
    }


def canonical_structure_fields(
    interpretation: Any | None,
    *,
    native_input: Mapping[str, Any] | None = None,
    shape_root: str | None = None,
) -> dict[str, Any]:
    """Serialize chord structure under the field that supplied its name."""
    if interpretation is None:
        native = {} if native_input is None else native_input
        naming_field = "inner"
    else:
        native = interpretation.native_input
        shape_root = interpretation.shape_root
        naming_field = interpretation.naming_field
    if naming_field not in {"inner", "extended"}:
        raise ValueError(f"unknown chord-naming field {naming_field!r}")

    def serialize() -> dict[str, Any]:
        members, _ = fold_notes(native.get("notes_ngen", ()))
        root = native.get("analytical_root_ngen")
        if root is None and interpretation is not None:
            # The source states no analytical root: the record keeps the root a Kernel rule gave.
            given = interpretation.normalizer_result.get("analytical_root")
            root = None if given is None else tables.class_ngen(given)
        bass = native.get("bass_ngen")
        base = native.get("application_base_ngen")
        root = None if root is None else fold_to_scope(root).ngen
        bass = None if bass is None else fold_to_scope(bass).ngen
        base = None if base is None else fold_to_scope(base).ngen
        if base is None:
            base = root
        from tools.tims_to_melo.chord_evidence import construction_choice
        chosen_name = None if interpretation is None else interpretation.normalizer_result.get("name")
        return {
            "construction_choice": construction_choice(chosen_name, "normalizer_result"),
            "bass_basis": "source_declared",
        "observation_status": "unavailable",
            "member_ngens": sorted(set(members)),
            "analytical_root_ngen": root,
            "application_base_ngen": base,
            "bass_ngen": bass,
            "shape_root_ngen": (
                None
                if shape_root is None
                else fold_to_scope(tables.class_ngen(shape_root)).ngen
            ),
        }

    if naming_field == "extended":
        with tables.extended_field():
            return serialize()
    return serialize()


def canonical_name_digest(chords: Iterable[Mapping[str, Any]]) -> str:
    """Fingerprint every chord's stable location and canonical name."""
    hasher = hashlib.sha256()
    for location, name in sorted(
        (str(chord.get("source_location") or ""), str(chord.get("canonical_melo_name") or ""))
        for chord in chords
    ):
        hasher.update(location.encode("utf-8"))
        hasher.update(b"\t")
        hasher.update(name.encode("utf-8"))
        hasher.update(b"\n")
    return hasher.hexdigest()


def attach_adjudications(entries: list, works: list, chords: list) -> None:
    """Attach identifier-first evidence at its declared work or chord grain."""
    by_work: dict[str, list] = {}
    by_location: dict[str, list] = {}
    for entry in entries:
        attach = entry.get("attach") or {}
        if "work_id" in attach:
            by_work.setdefault(str(attach["work_id"]), []).append(entry)
        elif "source_location" in attach:
            by_location.setdefault(str(attach["source_location"]), []).append(entry)
    for record in works:
        matched = by_work.get(str(record.get("work_id")))
        if matched:
            record["adjudications"] = matched
    for record in chords:
        matched = by_location.get(str(record.get("source_location")))
        if matched:
            record["adjudications"] = matched


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    with temporary.open("w", encoding="utf-8") as handle:
        json.dump(payload, handle, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
        handle.write("\n")
    temporary.replace(path)


def naming_provenance() -> dict[str, str]:
    """Content identities of the checked Kernel executable and its source adapters."""
    import hashlib
    from tools.chord_normalizer import kernel
    digest = hashlib.sha256()
    root = kernel.REPOSITORY
    files = sorted(path for directory in ('chord_normalizer', 'tims_to_melo')
                   for path in (root / 'tools' / directory).glob('*.py'))
    for path in files:
        digest.update(path.relative_to(root).as_posix().encode() + b'\0')
        digest.update(path.read_bytes() + b'\0')
    with kernel.program_path().open('rb') as handle:
        executable = hashlib.file_digest(handle, 'sha256').hexdigest()
    return dict(kernel_source_sha256=kernel.source_sha256(), kernel_executable_sha256=executable,
                adapter_source_sha256=digest.hexdigest())


def _replace_corpus_rows(
    path: Path, rows: list[dict[str, Any]], *, corpus_id: str = "distant-listening-corpus"
) -> None:
    """Replace one corpus's rows while retaining every other corpus."""
    from .stream_rows import rows as partition_rows, write as write_partition

    if not path.is_file():
        path.parent.mkdir(parents=True, exist_ok=True)
        licence = path.with_suffix(path.suffix + ".license")
        if not licence.is_file():
            licence.write_text(PARTITION_LICENCE, encoding="utf-8")
    retained = (
        row
        for row in (partition_rows(path) if path.is_file() else ())
        if (row.get("corpus_id") or row.get("provenance", {}).get("corpus_id")) != corpus_id
    )

    def stable_id(row: Mapping[str, Any]) -> str:
        for field in ("token_id", "event_id", "region_id", "work_id", "corpus_id"):
            if field in row:
                return f"{field}:{row[field]}"
        raise ValueError("canonical row has no stable identifier")

    # Evidence-bearing partitions can exceed several GB. Sort on disk so
    # retaining another corpus never materializes its complete proof payload.
    # The ordinal preserves the former stable-sort behavior for equal IDs.
    with TemporaryDirectory(prefix=".corpus-rows-", dir=path.parent) as directory:
        with closing(sqlite3.connect(str(Path(directory) / "rows.sqlite"))) as database:
            database.execute("PRAGMA temp_store=FILE")
            database.execute("CREATE TABLE records (identifier TEXT, ordinal INTEGER, payload TEXT)")
            database.executemany(
                "INSERT INTO records VALUES (?, ?, ?)",
                ((stable_id(row), ordinal, json.dumps(row, ensure_ascii=False, separators=(",", ":")))
                 for ordinal, row in enumerate(chain(retained, rows))),
            )
            ordered = database.execute("SELECT payload FROM records ORDER BY identifier, ordinal")
            write_partition(path, (json.loads(payload) for (payload,) in ordered))
    if path.name == 'chord-tokens.json':
        manifest_path = path.parent.parent / 'manifest.json'
        if manifest_path.is_file():
            manifest = json.loads(manifest_path.read_text())
            manifest.setdefault('partition_naming_provenance', {})[corpus_id] = naming_provenance()
            _write_json(manifest_path, manifest)


def merge_naming_markers(
    row: Mapping[str, str], markers: Mapping[str, str]
) -> dict[str, str]:
    """Strip the prior marker state, then apply the complete post-cascade state."""
    merged = {key: value for key, value in row.items() if not key.startswith("_melo_")}
    merged.update(markers)
    return merged

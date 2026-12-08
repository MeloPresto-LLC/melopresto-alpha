# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build the canonical lyric-source manifest for the SATB-100 lyric restoration from the adjudicated decisions file.

The decisions file (``lyric-decisions.json`` in the result root) records, per work, the adjudicated policy and its
evidence; this builder resolves and hashes every referenced source, carries the review queue and rights forward,
and writes ``lyric-source-manifest.json`` — the single lyric authority the production conversion consumes.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

import subprocess
from typing import Any

from .lyric_manifest import MANIFEST_SCHEMA, sha256_of, write_manifest

# Source roots (local corpus checkouts and the facsimile) are declared in the decisions file under "source_roots";
# this tool carries no local path of its own.
BACH_JS_LICENSE = "CC-BY-NC-SA-4.0 (Chorale-Corpus/Bach_JS transcription; underlying 16th-18th-century hymn texts and Bach's settings are public domain)"
GOUDIMEL_LICENSE = "CC-BY-NC-SA-4.0 (Chorale-Corpus/Goudimel_C transcription; the Marot/Bèze metrical text of 1562 and the 1565 print are public domain)"
MUSIC21_LICENSE = "music21 bundled corpus (BSD-3-Clause distribution of a public-domain MusicXML encoding; text by Paul Gerhardt 1653, public domain)"


class SourceRoots:
    def __init__(self, roots: dict[str, Any]) -> None:
        self.bach_js = Path(roots["bach_js"])
        self.bach_js_ms3 = self.bach_js / "389_chorale_settings/vocal_parts_only/MS3"
        self.goudimel = Path(roots["goudimel_c"])
        self.facsimile_volumes = {int(key): Path(value) for key, value in roots["facsimile_volumes"].items()}


def _git_revision(repo: Path) -> str | None:
    try:
        return subprocess.run(["git", "-C", str(repo), "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None


def _bach_js_setting(setting_id: str, metadata: dict[str, dict[str, str]]) -> dict[str, Any]:
    row = metadata[setting_id]
    return {
        "setting_id": setting_id,
        "work_title": row["workTitle"],
        "movement_title": row["movementTitle"],
        "subtitle_text": row["subtitle_text"].replace("\n", " "),
        "lyricist_text": row["lyricist_text"],
        "key_signature": row["KeySig"],
        "last_measure": int(row["last_mc"]),
        "last_measure_unfolded": int(row["last_mc_unfolded"]),
    }


def _load_metadata(roots: SourceRoots) -> dict[str, dict[str, str]]:
    import csv

    with (roots.bach_js / "metadata.tsv").open(encoding="utf-8") as handle:
        return {row["piece"]: row for row in csv.DictReader(handle, delimiter="\t")}


def build_manifest(result_root: Path, production_set: Path, queue_path: Path, decisions_path: Path) -> dict[str, Any]:
    production = json.loads(production_set.read_text(encoding="utf-8"))
    queue = json.loads(queue_path.read_text(encoding="utf-8"))
    decisions = json.loads(decisions_path.read_text(encoding="utf-8"))
    queue_by_id = {entry["work_id"]: entry for entry in queue["entries"]}
    decision_by_id = {item["work_id"]: item for item in decisions["works"]}
    roots = SourceRoots(decisions["source_roots"])
    metadata = _load_metadata(roots)
    facsimile_pages = decisions.get("facsimile_pages", {})
    facsimile_hashes = {volume: sha256_of(path) for volume, path in roots.facsimile_volumes.items()}
    revisions = {
        "Bach_JS": _git_revision(roots.bach_js),
        "Goudimel_C": _git_revision(roots.goudimel),
    }
    works = []
    for row in production["works"]:
        work_id = row["work_id"]
        decision = decision_by_id.get(work_id, {"policy": "preserve", "reason": "soprano underlay preserved from the production source score"})
        queue_entry = queue_by_id[work_id]
        record: dict[str, Any] = {
            "work_id": work_id,
            "family": queue_entry["family"],
            "title": row["title"],
            "catalogue": queue_entry.get("catalogue"),
            "language": queue_entry.get("language"),
            "target_score": {
                "path": row["score_path"],
                "sha256": row["score_sha256"],
                "source": row["score_source"],
                "revision": row["score_revision"],
            },
            "queue_id": queue_entry["queue_id"],
            "queue_cases": [case["case"] for case in queue_entry["cases"]],
            "policy": decision["policy"],
            "reason": decision.get("reason"),
            "replace_existing_lyrics": bool(decision.get("replace_existing_lyrics", False)),
            "evidence": decision.get("evidence", {}),
            "focused_review": list(decision.get("focused_review", [])),
            "rights": {"target_score": row.get("rights", {}).get("score")},
            "result": None,
        }
        if decision.get("layout_directives"):
            record["layout_directives"] = list(decision["layout_directives"])
        if decision.get("score_correction"):
            correction = dict(decision["score_correction"])
            sources = []
            for item in correction.get("sources", []):
                entry = dict(item)
                if entry.get("file"):
                    entry["sha256"] = sha256_of(Path(entry["file"]))
                sources.append(entry)
            correction["sources"] = sources
            for item in correction["corrections"]:
                if item.get("source") and item["source"].get("file"):
                    item["source"]["sha256"] = sha256_of(Path(item["source"]["file"]))
            record["score_correction"] = correction
        if decision["policy"] == "encoded-donor":
            donor = dict(decision["donor"])
            if donor["kind"] == "mscx":
                path = roots.bach_js_ms3 / f"{donor['setting_id']}.mscx"
                donor.update(
                    {
                        "path": str(path),
                        "sha256": sha256_of(path),
                        "repository": "https://github.com/Chorale-Corpus/Bach_JS (submodule johentsch/389_chorale_settings)",
                        "revision": revisions["Bach_JS"],
                        "license": BACH_JS_LICENSE,
                        "setting": _bach_js_setting(donor["setting_id"], metadata),
                    }
                )
            elif donor["kind"] == "musicxml":
                path = Path(donor["path"])
                donor.update({"path": str(path), "sha256": sha256_of(path), "license": donor.get("license", MUSIC21_LICENSE)})
            record["donor"] = donor
            record["rights"]["lyric_source"] = donor["license"]
        elif decision["policy"] == "text-alignment":
            text = dict(decision["text"])
            path = Path(text["path"])
            text["sha256"] = sha256_of(path)
            if text.get("derived_from"):
                text["derived_from"] = {**text["derived_from"], "sha256": sha256_of(Path(text["derived_from"]["path"]))}
            if record["family"] == "goudimel-psalm":
                number = int(work_id.rsplit("-", 1)[1])
                pages = facsimile_pages.get(str(number))
                text.setdefault("repository", "https://github.com/Chorale-Corpus/Goudimel_C")
                text.setdefault("revision", revisions["Goudimel_C"])
                text.setdefault("license", GOUDIMEL_LICENSE)
                text.setdefault("language", "French")
                text["facsimile"] = {
                    "print": "Les Pseaumes mis en rime françoise par Clément Marot et Théodore de Bèze, mis en musique à quatre parties par Claude Goudimel (Paris, 1565), BnF btv1b525015926 via IMSLP #498673/#498674",
                    "rights": "public domain (1565 print; digitisation by BnF/Gallica)",
                    "volume": pages["volume"] if pages else None,
                    "path": str(roots.facsimile_volumes[pages["volume"]]) if pages else None,
                    "sha256": facsimile_hashes[pages["volume"]] if pages else None,
                    "pdf_pages": [pages["first"], pages["last"]] if pages else None,
                    "comparison": decision.get("facsimile_comparison"),
                }
                text["edition_mapping"] = "Goudimel_C modern edition: the 1565 tenor cantus firmus is placed in the soprano, note values are halved, and the work is transposed to the When-in-Rome analysis key (Goudimel_C README); the strophe-1 text is therefore underlaid on the soprano."
                strophes = [block for block in path.read_text(encoding="utf-8").split("\n\n") if block.strip()]
                text["strophes_supplied"] = [str(index) for index in range(1, len(strophes) + 1)]
            record["text"] = text
            record["rights"]["lyric_source"] = text.get("license")
        elif decision["policy"] == "transcribed-underlay":
            underlay = dict(decision["underlay"])
            path = Path(underlay["path"])
            underlay["sha256"] = sha256_of(path)
            transcription = json.loads(path.read_text(encoding="utf-8"))
            underlay["score"] = transcription.get("score")
            underlay["reading_check"] = transcription.get("reading_check")
            record["underlay"] = underlay
            record["rights"]["lyric_source"] = (transcription.get("score") or {}).get("rights")
        elif decision["policy"] == "blocked":
            record["blocked_reason"] = decision["reason"]
            if decision.get("donor_evidence"):
                record["donor_evidence"] = decision["donor_evidence"]
            if decision.get("additional_sources"):
                record["additional_sources"] = decision["additional_sources"]
        works.append(record)
    manifest = {
        "schema": MANIFEST_SCHEMA,
        "generated": decisions.get("generated"),
        "plan": "SATB_100_LYRIC_RESTORATION_FINAL.md",
        "production_set": {"path": str(production_set), "sha256": sha256_of(production_set), "set_sha256": production["set_sha256"]},
        "lyric_queue": {"path": str(queue_path), "sha256": sha256_of(queue_path)},
        "decisions": {"path": str(decisions_path), "sha256": sha256_of(decisions_path)},
        "source_repositories": {
            "Bach_JS": {"path": str(roots.bach_js), "revision": revisions["Bach_JS"], "license": BACH_JS_LICENSE},
            "Goudimel_C": {"path": str(roots.goudimel), "revision": revisions["Goudimel_C"], "license": GOUDIMEL_LICENSE},
            "Goudimel_Facsimile": {"volumes": {str(volume): {"path": str(path), "sha256": facsimile_hashes[volume]} for volume, path in roots.facsimile_volumes.items()}},
        },
        "policy_counts": {
            policy: sum(1 for item in works if item["policy"] == policy) for policy in sorted({item["policy"] for item in works})
        },
        "works": works,
    }
    return manifest


def finalize_manifest(result_root: Path) -> dict[str, Any]:
    """Record every work's output hash, receipt hash, and restoration status in the manifest after regeneration."""
    from .lyric_manifest import load_manifest

    path = result_root / "lyric-source-manifest.json"
    manifest = load_manifest(path)
    results = json.loads((result_root / "PRODUCTION_100_RESULTS.json").read_text(encoding="utf-8"))
    if results.get("lyric_manifest_sha256") != manifest["manifest_sha256"]:
        raise ValueError("PRODUCTION_100_RESULTS.json was produced from a different lyric manifest")
    receipts = {item["work_id"]: item for item in results["receipts"]}
    for record in manifest["works"]:
        work_id = record["work_id"]
        receipt_path = result_root / work_id / "lyric-alignment-receipt.json"
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        output = result_root / work_id / f"{work_id}.melo.musicxml"
        record["result"] = {
            "status": receipt["status"],
            "refusal": receipt["refusal"],
            "output_path": str(output),
            "output_sha256": sha256_of(output),
            "receipt_path": str(receipt_path),
            "receipt_sha256": sha256_of(receipt_path),
            "conversion_accepted": receipts[work_id]["accepted"],
            "parts": receipt["parts"],
            "inserted_lyric_count": receipt.get("inserted_lyric_count"),
            "removed_lyric_count": len(receipt.get("removed_lyrics") or []),
        }
    manifest["input_manifest_sha256"] = manifest["manifest_sha256"]
    manifest["production_results"] = {"path": str(result_root / "PRODUCTION_100_RESULTS.json"), "sha256": sha256_of(result_root / "PRODUCTION_100_RESULTS.json")}
    manifest["result_counts"] = {status: sum(1 for item in manifest["works"] if item["result"]["status"] == status) for status in ("restored", "partial", "preserved", "blocked")}
    write_manifest(path, manifest)
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result_root", type=Path)
    parser.add_argument("--production-set", type=Path)
    parser.add_argument("--queue", type=Path)
    parser.add_argument("--decisions", type=Path)
    parser.add_argument("--finalize", action="store_true", help="record regeneration results into the existing manifest")
    args = parser.parse_args()
    if args.finalize:
        manifest = finalize_manifest(args.result_root)
        print(json.dumps({"result_counts": manifest["result_counts"], "manifest_sha256": manifest["manifest_sha256"]}, sort_keys=True))
        return 0
    decisions = args.decisions or args.result_root / "lyric-decisions.json"
    manifest = build_manifest(args.result_root, args.production_set, args.queue, decisions)
    digest = write_manifest(args.result_root / "lyric-source-manifest.json", manifest)
    print(json.dumps({"work_count": len(manifest["works"]), "policy_counts": manifest["policy_counts"], "manifest_sha256": digest}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

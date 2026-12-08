#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate and publish existing receiver profiles, using JSON Schema and Rego."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

if __package__:
    from .bootstrap_opa import require_opa
else:
    from bootstrap_opa import require_opa

ROOT = Path(__file__).resolve().parents[1]
PROFILE_DIR = Path("sdk/realtime-export/profiles")
CATALOG_DIR = Path("sdk/realtime-export/catalog")
KIT = Path("sdk/conformance/realtime-export")


class CatalogError(ValueError):
    pass


def read_json(path):
    def pairs(items):
        result = {}
        for k, v in items:
            if k in result:
                raise CatalogError(f"{path}: duplicate JSON key {k!r}")
            result[k] = v
        return result

    def number(raw):
        value = float(raw)
        if not math.isfinite(value):
            raise CatalogError(f"{path}: nonfinite number {raw}")
        return value

    def constant(raw):
        raise CatalogError(f"{path}: invalid JSON constant {raw}")

    try:
        return json.loads(
            Path(path).read_text(),
            object_pairs_hook=pairs,
            parse_float=number,
            parse_constant=constant,
        )
    except (OSError, ValueError) as error:
        raise CatalogError(str(error)) from error


def reference_node(document, fragment):
    """Resolve existing evidence anchors; this is addressing, not interpreting observations."""
    if not fragment:
        return document
    parts = fragment.split("/")
    if isinstance(document, dict) and "profiles" in document:
        node = document["profiles"][parts[0]]
        for part in parts[1:]:
            node = node[part]
        return node
    if isinstance(document, dict) and "results" in document:
        matches = [r for r in document["results"] if r.get("profile_id") == parts[0]]
        if len(matches) != 1:
            raise KeyError(fragment)
        node = matches[0]
        if len(parts) == 2:
            matches = [c for c in node["checks"] if c.get("name") == parts[1]]
            if len(matches) != 1:
                raise KeyError(fragment)
            return matches[0]
        if len(parts) != 1:
            raise KeyError(fragment)
        return node
    if isinstance(document, dict) and "measured" in document:
        matches = [r for r in document["measured"] if r.get("name") == fragment]
        if len(matches) != 1:
            raise KeyError(fragment)
        return matches[0]
    node = document
    for part in fragment.split("."):
        node = node[part]
    return node


def resolve_reference(root, reference):
    parsed = urlsplit(reference)
    result = {
        "reference": reference,
        "fragment": parsed.fragment,
        "path": parsed.path,
        "kind": "document",
        "exists": False,
        "node": {},
    }
    if parsed.scheme:
        result.update(
            kind="external", exists=parsed.scheme == "https" and bool(parsed.netloc)
        )
        return result  # Source URL is retained; an offline validator never claims to verify its content.
    relative = Path(parsed.path)
    # The existing short evidence/ citations are relative to the conformance kit.
    if parsed.path.startswith("evidence/"):
        relative = KIT / relative
    path = (root / relative).resolve()
    if not path.is_relative_to(root.resolve()):
        return result
    result["path"] = str(path.relative_to(root.resolve()))
    if not path.is_file():
        return result
    if path.suffix != ".json":
        result["exists"] = True
        return (
            result  # Narrative anchors are documentary citations, not measured records.
        )
    result["kind"] = "json"
    try:
        result["node"] = reference_node(read_json(path), parsed.fragment)
        result["exists"] = True
    except (KeyError, TypeError, IndexError):
        pass
    return result


def profile_references(profile):
    refs = list(profile["source_evidence"])
    for fact in profile["facts"]:
        refs += [r.strip() for r in fact.get("evidence", "").split(";") if r.strip()]
    return refs


def load_input(root):
    root = Path(root).resolve()
    rows = [
        {"path": str(p.relative_to(root)), "profile": read_json(p)}
        for p in sorted((root / PROFILE_DIR).glob("*.json"))
        if p.name != "schema.json"
    ]
    # Validate shape before attempting to traverse fields in an untrusted profile.
    validate_structure([r["profile"] for r in rows], root)
    references = sorted(
        {ref for row in rows for ref in profile_references(row["profile"])}
    )
    claims = []
    for path in [
        *sorted((root / KIT / "probe").glob("stage*-claims.json")),
        root / KIT / "android-aap/part1-claims.json",
    ]:
        claims += [
            {"path": str(path.relative_to(root)), "claim": c}
            for c in read_json(path)["profiles"]
        ]
    return {
        "profiles": rows,
        "evidence": [resolve_reference(root, ref) for ref in references],
        "claims": claims,
    }


def validate_structure(profiles, root=ROOT):
    profile_schema = read_json(root / PROFILE_DIR / "schema.json")
    catalog_schema = read_json(root / CATALOG_DIR / "schema.json")
    registry = Registry().with_resource(
        profile_schema["$id"], Resource.from_contents(profile_schema)
    )
    errors = sorted(
        Draft202012Validator(catalog_schema, registry=registry).iter_errors(profiles),
        key=lambda e: str(list(e.path)),
    )
    if errors:
        raise CatalogError(
            "\n".join(
                f'SCHEMA profile path /{"/".join(map(str,e.path))}: {e.message}'
                for e in errors
            )
        )


def validate_input(data, root=ROOT):
    profiles = [row["profile"] for row in data["profiles"]]
    validate_structure(profiles, root)
    try:
        opa = require_opa()
        run = subprocess.run(
            [
                str(opa),
                "eval",
                "--strict-builtin-errors",
                "--format=json",
                "--data",
                str(root / CATALOG_DIR / "policy.rego"),
                "--stdin-input",
                "data.melopresto.catalog.violations",
            ],
            input=json.dumps(data, allow_nan=False),
            text=True,
            capture_output=True,
            timeout=30,
        )
        reply = json.loads(run.stdout)
        if run.returncode or reply.get("errors"):
            raise CatalogError(f"OPA evaluation failed: {run.stderr or run.stdout}")
        results = reply.get("result", [])
        if len(results) != 1 or len(results[0].get("expressions", [])) != 1:
            raise CatalogError("OPA returned no catalog decision; publication refused")
        violations = results[0]["expressions"][0].get("value")
        if not isinstance(violations, list) or any(
            not isinstance(v, dict)
            or not all(k in v for k in ("rule", "profile", "message"))
            for v in violations
        ):
            raise CatalogError(
                "OPA returned a malformed catalog decision; publication refused"
            )
    except (
        OSError,
        RuntimeError,
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        subprocess.TimeoutExpired,
    ) as error:
        raise CatalogError(str(error)) from error
    if violations:
        raise CatalogError("\n".join(json.dumps(v, sort_keys=True) for v in violations))
    return profiles


def validate_catalog(root=ROOT):
    return validate_input(load_input(root), root)


def check_measurements(root):
    run = subprocess.run(
        [sys.executable, str(root / KIT / "probe/probe_to_facts.py"), "--check"],
        text=True,
        capture_output=True,
    )
    if run.returncode:
        raise CatalogError(run.stdout + run.stderr)


def publish(profiles, output):
    text = json.dumps(profiles, indent=2, ensure_ascii=False, allow_nan=False) + "\n"
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w", encoding="utf-8", dir=output.parent, delete=False
        ) as file:
            temporary = Path(file.name)
            file.write(text)
        os.replace(temporary, output)
    finally:
        if temporary:
            temporary.unlink(missing_ok=True)
    return hashlib.sha256(text.encode()).hexdigest()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        help="atomically write the verified application-profile JSON array",
    )
    args = parser.parse_args(argv)
    try:
        require_opa()  # fail before expensive checks; never download inside a verifier
        check_measurements(ROOT)
        profiles = validate_catalog(ROOT)
        if args.output:
            digest = publish(profiles, args.output)
            print(
                f"Published {len(profiles)} validated receiver profiles: {args.output} (sha256 {digest})"
            )
        else:
            print(
                f"{len(profiles)} receiver profiles pass JSON Schema, Rego and measured-evidence checks"
            )
        return 0
    except (CatalogError, OSError, RuntimeError) as error:
        print(f"Receiver catalog refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

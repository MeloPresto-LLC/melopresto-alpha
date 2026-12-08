"""Per-work review-register slice loading, and the typed JSON<->XML encoding
used for MeloPresto review structures inside extMeta.

Encoding rules (namespace urn:melopresto:mei:1): a JSON object becomes jm:o, an
array jm:a, a string jm:s, a number jm:num (text = the shortest round-trip
decimal produced by json.dumps, re-parsed exactly), a boolean jm:b, and null
jm:z. A member of an object carries its key in @n. This is structured, typed,
schema-validated XML — every leaf is an addressable node — never an opaque
JSON string. Fields whose authority is a native MEI carrier are removed
before encoding and re-merged after decoding (see spec/MAPPING.md).
"""

import json
import hashlib
import math
from copy import deepcopy
from pathlib import Path
from lxml import etree

from . import JM_NS


def jm(tag):
    return f"{{{JM_NS}}}{tag}"


def attach_ready_analysis(review, manifest_path, receipt_path, musicxml_path):
    """Retain the complete selected-analysis artifact in the existing typed review carrier.

    The converter receipt binds the source boundary to the emitted MusicXML.
    This transport check does not replace the common Melo-Ready validator.
    """
    raw = Path(manifest_path).read_bytes()
    document = json.loads(raw)
    receipt = json.loads(Path(receipt_path).read_bytes())
    if (document.get('schema') != 'melopresto.melo-ready.v1'
        or receipt.get('schema') != 'melopresto.melo-ready-validation.v1'
        or receipt.get('ready') is not True
        or receipt.get('package_sha256') != hashlib.sha256(raw).hexdigest()
        or receipt.get('output_sha256') != hashlib.sha256(Path(musicxml_path).read_bytes()).hexdigest()):
        raise ValueError('Melo-Ready analysis, conversion receipt and MusicXML do not match')
    if review is None:
        resources = {r['id']: r for r in document['resources']}
        score = resources[document['anchors']['score_resource_id']]
        analysis = next((r for r in document['resources'] if r['role'] == 'source-analysis'), score)
        review = dict(schema='melopresto.selected-analysis-review.v1', review_agent=document['provenance']['producer'],
            transitions=[], work=dict(work_id=document['work']['id'], catalogue=None,
                source=dict(score_path=score['uri'], score_sha256=score['sha256'], score_revision=None,
                    analysis_path=analysis['uri'], analysis_sha256=analysis['sha256'], analysis_revision=None),
                focused_review=dict(reasons=[]), audit_history=[]))
    else:
        review = deepcopy(review)
    if review['work']['work_id'] != document['work']['id']:
        raise ValueError('Melo-Ready analysis and review identify different works')
    review['work']['selected_analysis'] = dict(manifest=document, validation_receipt=receipt,
        manifest_sha256=hashlib.sha256(raw).hexdigest())
    return review


def load_slice(register_path, work_id):
    reg = json.load(open(register_path))
    work = [w for w in reg["works"] if w["work_id"] == work_id]
    if len(work) != 1:
        raise KeyError(f"work {work_id}: {len(work)} register entries")
    transitions = [t for t in reg["transitions"] if t["work_id"] == work_id]
    return {"work": work[0], "transitions": transitions,
            "schema": reg["schema"],
            "review_agent": (reg.get("plan") or {}).get("reviewer")}


def slice_to_review(sl):
    """A fixture-local review slice (one work, its transitions, the register
    schema, and the register plan's responsible review agent) as the review
    dict the writer, reader, snapshot, and gates share."""
    return {"work": sl["work"], "transitions": sl["transitions"],
            "schema": sl["schema"], "review_agent": sl.get("review_agent")}


def encode_value(parent, value, name=None):
    def mk(tag):
        el = etree.SubElement(parent, jm(tag))
        if name is not None:
            el.set("n", name)
        return el

    if value is None:
        mk("z")
    elif isinstance(value, bool):
        mk("b").text = "true" if value else "false"
    elif isinstance(value, (int, float)):
        mk("num").text = json.dumps(value, allow_nan=False)
    elif isinstance(value, str):
        el = mk("s")
        el.text = value
    elif isinstance(value, list):
        el = mk("a")
        for item in value:
            encode_value(el, item)
    elif isinstance(value, dict):
        el = mk("o")
        for k, v in value.items():
            encode_value(el, v, name=k)
    else:
        raise TypeError(f"unencodable {type(value)}")


def decode_value(el):
    qualified = etree.QName(el)
    if qualified.namespace != JM_NS:
        raise ValueError('review value has an unrelated namespace')
    tag = qualified.localname
    if tag == "z":
        return None
    if tag == "b":
        if el.text not in ('true', 'false'):
            raise ValueError('review boolean must be true or false')
        return el.text == "true"
    if tag == "num":
        value = json.loads(el.text)
        if isinstance(value, bool) or not isinstance(value, (int, float)) or (isinstance(value, float) and not math.isfinite(value)):
            raise ValueError('review number must be a finite JSON number')
        return value
    if tag == "s":
        return el.text or ""
    if tag == "a":
        return [decode_value(c) for c in el]
    if tag == "o":
        result = {}
        for child in el:
            key = child.get('n')
            if key is None or key in result:
                raise ValueError('review object requires distinct named members')
            result[key] = decode_value(child)
        return result
    raise ValueError(f"unknown jm value element {tag}")


def strip_fields(obj, dotted_paths):
    """Return a deep copy of obj with the given dotted field paths removed
    (used to drop natively-carried fields before jm encoding)."""
    obj = json.loads(json.dumps(obj))
    for path in dotted_paths:
        parts = path.split(".")
        cur = obj
        ok = True
        for p in parts[:-1]:
            if isinstance(cur, dict) and p in cur:
                cur = cur[p]
            else:
                ok = False
                break
        if ok and isinstance(cur, dict) and parts[-1] in cur:
            del cur[parts[-1]]
    return obj


def set_field(obj, dotted, value):
    parts = dotted.split(".")
    cur = obj
    for p in parts[:-1]:
        cur = cur.setdefault(p, {})
    cur[parts[-1]] = value


# Work-record fields whose authority is a native MEI header carrier and which
# are therefore NOT repeated inside the jm:review encoding.
WORK_NATIVE_FIELDS = [
    "work_id",
    "catalogue",
    "source.score_path", "source.score_sha256", "source.score_revision",
    "source.analysis_path", "source.analysis_sha256", "source.analysis_revision",
]

# Transition-record fields whose authority is the native melo-adjudication
# annot (category, prose notes, reviewer identity, evidence pointers).
TRANSITION_NATIVE_FIELDS = [
    "work_id",
    "final_outcome",
    "candidate_evidence",
    "musical_review.notes",
    "musical_review.reviewer",
    "source_analysis.path",
]

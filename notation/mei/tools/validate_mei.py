#!/usr/bin/env python3
"""Full MeloPresto MEI validation gate for one file:

1. RelaxNG: the generated driver schema/mei-melo.rng (official mei-CMN with
   the extMeta payload pinned to the MeloPresto extension grammar), via xmllint.
2. Schematron, two layers via SaxonC: the official MEI 5.1 content rules
   extracted from mei-CMN.rng (schema/mei-official.sch.xsl) and the
   MeloPresto profile's own rules (schema/melo-mei.sch.xsl). Every official
   check is fatal, including the ones MEI marks role="warning": the profile
   is designed to raise none (owner decisions 1a/2b, 2026-09-14).
3. Exact checks xmllint and Schematron cannot express:
   - native ambitus equals the conventional projection of the MeloPresto extent
     hull, joined through Kernel-written note identities (never re-derived
     tuning arithmetic);
   - every tstamp projection (tonal states, chord names, adjudications)
     agrees with the exact rational offset in the MeloPresto record under the
     governing meter;
   - a chord name uses startid exactly when a note or rest attack exists at
     its offset in its part;
   - note-identity cardinality: every pitched note in a MeloPresto part has
     exactly one identity record;
   - xml:id uniqueness and full review-record decodability.

Exit 0 = valid; nonzero with one line per failure.
"""

import subprocess
import sys
import pathlib
from fractions import Fraction

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

from lxml import etree  # noqa: E402
from melomei import MEI_NS, XML_NS, JM_NS  # noqa: E402
from melomei.meiread import read_mei  # noqa: E402
from melomei.meiwrite import ACCID_INV, fmt_tstamp  # noqa: E402
from melomei.extent import extent_hull  # noqa: E402

NS = {"m": MEI_NS, "jm": JM_NS}
XID = "{%s}id" % XML_NS


def _pitch_num(step, octv):
    return octv * 7 + {"C": 0, "D": 1, "E": 2, "F": 3, "G": 4, "A": 5, "B": 6}[step]


def validate(path, skip_rng=False, skip_sch=False):
    errors = []
    path = str(path)

    if not skip_rng:
        r = subprocess.run(["xmllint", "--relaxng", str(ROOT / "schema/mei-melo.rng"),
                            "--noout", path], capture_output=True, text=True)
        if r.returncode != 0:
            errors.append(f"relaxng: {r.stderr.strip().splitlines()[0]}")

    if not skip_sch:
        for label, xsl in (("mei-official", "schema/mei-official.sch.xsl"),
                           ("schematron", "schema/melo-mei.sch.xsl")):
            r = subprocess.run([sys.executable, str(ROOT / "tools/schematron.py"),
                                str(ROOT / xsl), path],
                               capture_output=True, text=True)
            if r.returncode != 0:
                # one error per failed assertion: the runner prints the node
                # path and message on one line and wraps long messages onto
                # continuation lines, which belong to the same error
                for line in (r.stdout + r.stderr).strip().splitlines():
                    if not line.strip() or "fails to validate" in line:
                        continue
                    if line.startswith("/") or not errors or not errors[-1].startswith(label + ":"):
                        errors.append(f"{label}: {line.strip()}")
                    else:
                        errors[-1] = (errors[-1] + " " + line.strip())
                for i, e in enumerate(errors):
                    if e.startswith(label + ":"):
                        errors[i] = " ".join(e.split())[:300]

    tree = etree.parse(path)
    root = tree.getroot()

    # xml:id uniqueness
    seen = set()
    for el in root.iter():
        i = el.get(XID)
        if i is not None:
            if i in seen:
                errors.append(f"duplicate xml:id {i}")
            seen.add(i)

    try:
        model, review = read_mei(path)
        _exact_checks(root, model, review, errors)
    except Exception as e:  # noqa: BLE001
        errors.append(f"reconstruction or exact checks failed: {e}")
    return errors


def _exact_checks(root, model, review, errors):
    meters = []
    cur = None
    for mi in model["measures"]:
        if mi["time"]:
            cur = (mi["time"]["beats"], mi["time"]["beat_type"])
        meters.append(cur or (4, 4))

    # identity cardinality + projection table per part
    for pidx, part in enumerate(model["parts"]):
        selected = (((review or {}).get('work') or {}).get('selected_analysis') or {}).get('manifest') or {}
        for staff in selected.get('configurations', []):
            if staff['part'] == part.get('source_part', part['id']) and staff['staff'] == part.get('source_staff', 1):
                declared = staff.get('empty_span_range')
                if declared and part.get('source_range') != {k: declared[k] for k in ('low_key', 'high_key')}:
                    errors.append(f"part {part['id']}: source range differs from selected empty-span inputs")
        pitched = [n for n in part["notes"] if not n["rest"]]
        missing = [n for n in pitched if n["melo"] is None]
        if part["states"] and missing:
            errors.append(f"part {part['id']}: {len(missing)} pitched notes "
                          "lack a MeloPresto identity record")
        # ambitus agreement: the hull resolved per state (melomei.extent)
        sd = root.xpath(f"//m:staffDef[@n='{pidx + 1}']", namespaces=NS)
        amb = sd[0].xpath("m:ambitus/m:ambNote", namespaces=NS) if sd else []
        if part["states"]:
            hull = extent_hull(model, pidx, review)
            if hull:
                lo, hi = hull
                if len(amb) != 2:
                    errors.append(f"part {part['id']}: ambitus missing or malformed")
                else:
                    for an, want, which in [(amb[0], lo, "lowest"), (amb[1], hi, "highest")]:
                        got = (an.get("pname", "").upper(),
                               ACCID_INV.get(an.get("accid")),
                               int(an.get("oct", -1)))
                        wnorm = (want[0], want[1] or None, want[2])
                        if got != wnorm or an.get("type") != which:
                            errors.append(
                                f"part {part['id']}: ambitus {which} {got} does not "
                                f"agree with the exact MeloPresto extent projection {wnorm}")

    # tonal-state tstamp agreement (link-driven: jm:state/@annot -> annot)
    annots_by_id = {a.get(XID): a for a in root.xpath("//m:annot", namespaces=NS)}
    for se in root.xpath("//jm:state", namespaces=NS):
        a = annots_by_id.get((se.get("annot") or "").lstrip("#"))
        if a is None:
            continue
        ts = a.get("tstamp")
        midx = int(se.get("measure")) - 1
        want = fmt_tstamp(Fraction(se.get("off")), meters[midx])
        if ts is not None and ts != want:
            errors.append(f"state {se.get(XID)}: tstamp {ts} disagrees "
                          f"with exact offset {se.get('off')} (expected {want})")

    # harm timing: startid exactly when an attack exists in the harm's part,
    # keyed by staff position (a part-id is optional in the profile)
    attacks = {}
    for pidx, part in enumerate(model["parts"]):
        for n in part["notes"]:
            if not n["chord"] and not n["grace"]:
                attacks.setdefault(pidx, set()).add((n["m"], n["off"]))
    harms_by_id = {h.get(XID): h for h in root.xpath("//m:harm", namespaces=NS)}
    harm_docorder = [h for h in root.xpath("//m:harm", namespaces=NS)
                     if "melo-chord-name" in (h.get("type") or "").split()]
    for el, h in zip(harm_docorder, model["harmony"]):
        hk = el.get(XID) or f"docorder-{harm_docorder.index(el) + 1}"
        has_attack = (h["m"], h["off"]) in attacks.get(int(el.get("staff", "1")) - 1, set())
        if has_attack and el.get("startid") is None:
            errors.append(f"harm {hk}: attack exists at {h['off']} but no startid")
        if not has_attack and el.get("tstamp") is None:
            errors.append(f"harm {hk}: no attack at {h['off']} but no exact tstamp")
        if el.get("tstamp") is not None:
            want = fmt_tstamp(Fraction(h["off"]), meters[h["m"]])
            if el.get("tstamp") != want:
                errors.append(f"harm {hk}: tstamp {el.get('tstamp')} disagrees with "
                              f"exact offset {h['off']} (expected {want})")

    # adjudication tstamp agreement (link-driven)
    if review:
        starts = [Fraction(s) for s in model["_measure_starts"]]
        adj_recs = root.xpath("//jm:adjudication", namespaces=NS)
        for t, rec in zip(review["transitions"], adj_recs):
            a = annots_by_id.get((rec.get("annot") or "").lstrip("#"))
            if a is None:
                errors.append(f"transition {t['transition_id']}: adjudication "
                              "annotation missing")
                continue
            abs_q = Fraction(t["offset_quarter_notes"])
            mi = max(i for i, s in enumerate(starts) if s <= abs_q)
            off = abs_q - starts[mi]
            want = fmt_tstamp(off, meters[mi])
            if a.get("tstamp") != want:
                errors.append(f"adjudication for {t['transition_id']}: tstamp "
                              f"{a.get('tstamp')} disagrees with exact offset "
                              f"{t['offset_quarter_notes']}")


def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--skip-rng", action="store_true")
    ap.add_argument("--skip-schematron", action="store_true")
    args = ap.parse_args()
    bad = 0
    for f in args.files:
        errs = validate(f, skip_rng=args.skip_rng, skip_sch=args.skip_schematron)
        if errs:
            bad += 1
            print(f"INVALID {f}")
            for e in errs:
                print(f"  {e}")
        else:
            print(f"valid {f}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Historical version-4 validation only; current V5 uses its canonical document oracle.

Compare every MeloPresto note in each input with pinned Kernel projections.

The script performs transport parsing and exact vector lookup only. It never
computes pitch. Missing state/vector coverage is a failure, so a successful
run cannot silently skip a retained note.
"""

import json
import sys
import xml.etree.ElementTree as ET

from melo_timing import timed_music_data

MELO = "urn:melopresto:musicxml:4"
J = f"{{{MELO}}}"


def number(value):
    return round(float(value), 9)


def reference_signature(reference):
    if reference == "none" or reference is None:
        return ("none",)
    if "reference-pitch" in reference:
        return ("reference-pitch", int(reference["reference-pitch"]["key_number"]))
    if "pitch-class" in reference:
        return ("pitch-class", int(reference["pitch-class"]["pitch_class"]))
    if "frequency-hz" in reference:
        return ("frequency-hz", number(reference["frequency-hz"]["hertz"]))
    raise ValueError(f"unknown vector reference {reference}")


def vector_state_signature(state):
    return (
        tuple(state["scale"]),
        int(state["collection_rotation"]),
        int(state["mode_rotation"]),
        number(state["generator_cents"]),
        number(state["period_cents"]),
        int(state["embedding"]["large_steps"]),
        int(state["embedding"]["small_steps"]),
        reference_signature(state.get("reference")),
    )


def xml_reference_signature(state):
    reference = state.find(J + "reference")
    if reference is None or reference.find(J + "none") is not None:
        return ("none",)
    pitch = reference.find(J + "reference-pitch")
    if pitch is not None:
        return ("reference-pitch", int(pitch.get("key-number")))
    pitch_class = reference.find(J + "pitch-class")
    if pitch_class is not None:
        return ("pitch-class", int(pitch_class.get("value", pitch_class.text)))
    frequency = reference.find(J + "frequency-hz")
    if frequency is not None:
        return ("frequency-hz", number(frequency.get("hertz", frequency.text)))
    raise ValueError("unknown MusicXML MeloPresto reference")


def xml_state_signature(state):
    scale = state.find(J + "scale")
    embedding = state.find(J + "embedding")
    return (
        tuple(step.text.strip() for step in scale.findall(J + "step")),
        int(state.findtext(J + "collection-rotation")),
        int(state.findtext(J + "mode-rotation")),
        number(state.findtext(J + "generator-cents")),
        number(state.findtext(J + "period-cents")),
        int(embedding.get("large-steps")),
        int(embedding.get("small-steps")),
        xml_reference_signature(state),
    )


def main():
    if len(sys.argv) < 3:
        print("usage: melo_semantics.py <vectors.json> <fixture.musicxml>...")
        return 2
    vectors = json.load(open(sys.argv[1], encoding="utf-8"))
    oracle = {}
    for case in vectors.get("note_projection_cases", []):
        expected = case["expected"]
        key = (vector_state_signature(case["state"]), case["nPer"], case["nGen"])
        oracle[key] = (expected["step"], expected["alter"], expected["octave"])

    checked = 0
    failures = []
    uncovered = []
    for path in sys.argv[2:]:
        root = ET.parse(path).getroot()
        for part in root.findall("part"):
            states = {}
            for _, measure, child, _ in timed_music_data(part):
                if child.tag == "attributes":
                    attributes = child
                    for state in attributes.findall(J + "staff-state"):
                        states[int(state.get("number", "1"))] = xml_state_signature(state)
                elif child.tag == "note":
                    note = child
                    identity = note.find(J + "pitch")
                    if identity is None:
                        continue
                    staff = int(note.findtext("staff", "1"))
                    state = states.get(staff)
                    n_per = int(identity.get("n-per"))
                    n_gen = int(identity.get("n-gen"))
                    key = (state, n_per, n_gen)
                    if state is None or key not in oracle:
                        uncovered.append(f"{path}: measure {measure.get('number')} staff {staff} identity ({n_per},{n_gen})")
                        continue
                    standard = note.find("pitch")
                    if standard is None:
                        failures.append(f"{path}: identity ({n_per},{n_gen}) has no adjacent standard pitch")
                        continue
                    checked += 1
                    actual = (
                        standard.findtext("step"),
                        int(standard.findtext("alter", "0")),
                        int(standard.findtext("octave")),
                    )
                    if actual != oracle[key]:
                        failures.append(
                            f"{path}: measure {measure.get('number')} identity ({n_per},{n_gen}): "
                            f"fixture {actual} != Kernel {oracle[key]}"
                        )
    for message in uncovered:
        print(f"uncovered: {message}")
    for message in failures:
        print(message)
    if checked == 0:
        print("no MeloPresto notes were checked")
    return 1 if uncovered or failures or checked == 0 else 0


if __name__ == "__main__":
    sys.exit(main())

"""Canonical semantic snapshot and comparison.

One snapshot shape is produced from either representation (MeloPresto MusicXML +
review slice, or MeloPresto MEI alone). Parity is deep equality. Normalizations,
all documented in spec/MAPPING.md: voices are renumbered ordinally per
measure; alter 0 equals absent; barlines reduce to their semantic kind;
part and harmony identity is ordinal (staff number), never the arbitrary
MusicXML part-id handle;
notes sort stably by (measure, voice-rank); visual layout is not present.
"""

import json
from fractions import Fraction


def _voice_rank_table(part_notes):
    """Per measure: original voice label -> ordinal rank (sorted numerically)."""
    by_measure = {}
    for n in part_notes:
        by_measure.setdefault(n["m"], set()).add(n["voice"])
    return {m: {v: i + 1 for i, v in enumerate(sorted(vs, key=lambda x: int(x)))}
            for m, vs in by_measure.items()}


def _norm_barline(b):
    out = {}
    r = b.get("right", {})
    if r.get("repeat") == "backward":
        out["right"] = "rptend"
    elif r.get("style") == "light-heavy":
        out["right"] = "end"
    elif r.get("style") == "light-light":
        out["right"] = "dbl"
    left = b.get("left", {})
    if left.get("repeat") == "forward":
        out["left"] = "rptstart"
    return out


def _norm_note(n, vrank):
    # deep-copy lyric dicts: normalization must never mutate the input model
    lyrics = sorted((dict(ly) for ly in n["lyrics"]),
                    key=lambda x: (len(x["number"]), x["number"]))
    for lyric in lyrics:
        lyric['syllabic'] = lyric['syllabic'] or 'single'
    return {
        "m": n["m"], "off": n["off"], "dur": str(n["dur"]),
        "voice": vrank[n["m"]][n["voice"]],
        "rest": n["rest"], "measure_rest": n["measure_rest"],
        "grace": n["grace"], "grace_slash": n["grace_slash"],
        "chord": n["chord"], "type": n["type"], "dots": n["dots"],
        "pitch": ([n["pitch"][0], n["pitch"][1] or None, n["pitch"][2]]
                  if n["pitch"] else None),
        "melo": n["melo"], "tie": n["tie"], "fermata": n["fermata"],
        "lyrics": lyrics,
    }


def _vacuous_extends(part_notes):
    """(note-index, verse-number) pairs whose lyric extension spans no time:
    the next sounded note of the same voice carries the next syllable of the
    same verse immediately, so the extension performs and renders
    identically to none. Normalized to absent on both sides."""
    out = set()
    order = sorted((i for i, n in enumerate(part_notes)
                    if not n["grace"] and not n["chord"]),
                   key=lambda i: (part_notes[i]["m"], Fraction(part_notes[i]["off"]),
                                  int(part_notes[i]["voice"])))
    for pos, i in enumerate(order):
        n = part_notes[i]
        for ly in n["lyrics"]:
            if not ly["extend"]:
                continue
            for j in order[pos + 1:]:
                nxt = part_notes[j]
                if nxt["voice"] != n["voice"]:
                    continue
                if nxt["rest"]:
                    break
                if any(l2["number"] == ly["number"] for l2 in nxt["lyrics"]):
                    out.add((i, ly["number"]))
                break
    return out


def build_snapshot(model, review):
    parts = []
    for p in model["parts"]:
        vrank = _voice_rank_table(p["notes"])
        vacuous = _vacuous_extends(p["notes"])
        # verse identity is EXACT: a lone verse 2 is a different fact from
        # verse 1 (Codex acceptance-review finding, 2026-08-26)
        notes = []
        for i, n in enumerate(p["notes"]):
            norm = _norm_note(n, vrank)
            for ly in norm["lyrics"]:
                if (i, ly["number"]) in vacuous:
                    ly["extend"] = False
            notes.append(norm)
        # deterministic order: time, voice, grace-first, then pitch
        def order_key(n):
            return (n["m"], n["voice"], Fraction(n["off"]),
                    0 if n["grace"] else 1,
                    tuple(str(x) for x in (n["pitch"] or [])))
        notes = sorted(notes, key=order_key)
        def canon_change(c):
            # end-of-measure and start-of-next-measure are the same instant
            # (a clef change engraves before the barline); canonicalize to
            # the next measure's start.
            c = dict(c)
            m_ = c["measure"]
            while (m_ + 1 < len(model["measures"])
                   and Fraction(c["off"]) == Fraction(model["measures"][m_]["len"])):
                m_ += 1
                c["measure"] = m_
                c["off"] = "0/1"
            return c

        key_changes = sorted((canon_change(c) for c in p.get("key_changes") or []),
                             key=lambda c: (c["measure"], Fraction(c["off"])))
        clef_changes = sorted((canon_change(c) for c in p.get("clef_changes") or []),
                              key=lambda c: (c["measure"], Fraction(c["off"])))
        parts.append({
            "source_part": next(i for i, value in enumerate(dict.fromkeys(item.get('source_part', item['id']) for item in model['parts'])) if value == p.get('source_part', p['id'])),
            "source_staff": p.get('source_staff', 1),
            "name": p["name"] or None, "abbrev": p["abbrev"] or None,
            "clef": p["clef"], "key": p["key"],
            "key_changes": key_changes,
            "clef_changes": clef_changes,
            "states": [
                {"measure": s["measure"], "off": s["off"],
                 "staff_state": s["verbatim"],
                 "tone_diamond": s["parsed"]["tone_diamond"],
                 **({"change": s["change"]} if s.get("change") else {})}
                for s in p["states"]],
            "notes": notes,
            "trajectories": p.get("trajectories") or [],
        })
    measures = [
        {"number": mi["number"], "implicit": mi["implicit"],
         "time": mi["time"], "barline": _norm_barline(mi["barline"]),
         "len": str(mi["len"])}
        for mi in model["measures"]]
    ambit = model.get("tonic_ambit")
    if ambit is None:
        for p in model["parts"]:
            if p["states"]:
                ambit = p["states"][0]["parsed"]["tonic_ambit"]
                break
    # Tempo normalizes to (a) the effective bpm timeline with consecutive
    # duplicates collapsed (four identical sound tempos and one equivalent
    # mark perform identically) and (b) the exact printed metronome fields
    # where present.
    timeline = []
    printed = []
    for t in sorted(model["tempo"], key=lambda t: (t["m"], Fraction(t["off"]))):
        bpm = None
        if t.get("sound_tempo") is not None:
            bpm = float(t["sound_tempo"])
        elif t.get("per_minute") is not None:
            try:
                bpm = float(t["per_minute"])
            except ValueError:
                bpm = None
        if bpm is not None and (not timeline or timeline[-1]["bpm"] != bpm):
            timeline.append({"m": t["m"], "off": t["off"], "bpm": bpm})
        if t.get("beat_unit") is not None or (
                t.get("per_minute") is not None and t.get("sound_tempo") is None):
            printed.append({"m": t["m"], "off": t["off"],
                            "beat_unit": t.get("beat_unit"),
                            "per_minute": t.get("per_minute")})

    snap = {
        "work": model["work"],
        "melody_part": model.get("melody_part"),
        "reference_timeline": model["reference_timeline"],
        "tonic_ambit": ambit,
        "provenance": model.get("provenance"),
        "encoding": model.get("encoding"),
        "misc": model.get("misc") or [],
        "measures": measures,
        "parts": parts,
        "tempo": {"timeline": timeline, "printed": printed},
        "harmony": sorted(
            ({k: v for k, v in h.items() if k != "part"} for h in model["harmony"]),
            key=lambda h: (h["m"], Fraction(h["off"]), h["name"] or "", h["staff"])),
        "review": review,
    }
    return json.loads(json.dumps(snap, sort_keys=True))


def diff_snapshots(a, b, path="$"):
    """Yield (path, a-value, b-value) leaf differences."""
    if type(a) is not type(b):
        yield (path, a, b)
        return
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                yield (f"{path}.{k}", "<missing>", b[k])
            elif k not in b:
                yield (f"{path}.{k}", a[k], "<missing>")
            else:
                yield from diff_snapshots(a[k], b[k], f"{path}.{k}")
    elif isinstance(a, list):
        if len(a) != len(b):
            yield (f"{path}#len", len(a), len(b))
        for i, (x, y) in enumerate(zip(a, b)):
            yield from diff_snapshots(x, y, f"{path}[{i}]")
    else:
        if a != b:
            yield (path, a, b)

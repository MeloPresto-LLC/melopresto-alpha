"""The conventional projection of a part's extent hull.

Every MeloPresto staff state carries an extent (lower and upper lattice
identities). A lattice identity names a pitch only relative to the state it
belongs to, so each bound is resolved through the Kernel-written identity of
a note that sounds INSIDE that state's span, never through a note of another
state. The hull is then the lowest and the highest of the projected bounds,
ordered by sounding height with the alteration counted (C4 is below C#4).

Audit 2026-09-14: the earlier join looked identities up across the whole
part and ordered by letter and octave only, so a part whose states projected
to both C4 and C#4 could publish C#4 as its lowest note.
"""

from fractions import Fraction
from lxml import etree

_STEP_SEMITONES = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def pitch_height(p):
    """Sounding height in semitones of a (step, alter, octave) pitch."""
    return p[2] * 12 + _STEP_SEMITONES[p[0]] + (p[1] or 0)


def extent_hull(model, pidx, review=None):
    """(lowest, highest) conventional pitches of the part's extent hull, or
    None when a bound has no identified note inside its state's span."""
    part = model["parts"][pidx]
    receipt = (((review or {}).get('work') or {}).get('selected_analysis') or {}).get('validation_receipt') or {}
    projections = [p for p in receipt.get('extent_projections', [])
                   if p['part'] == part.get('source_part', part['id']) and p['staff'] == part.get('source_staff', 1)]
    if len(projections) > 1:
        raise ValueError('duplicate Kernel extent projection for source staff')
    states = part["states"]
    if not states:
        return None
    starts = [Fraction(s) for s in model["_measure_starts"]]
    reference = etree.fromstring(model['reference_timeline'].encode())
    key_times = [Fraction(int(e.get('numerator')), int(e.get('denominator'))) * 4
                 for e in reference if etree.QName(e).localname == 'relative-key-change']

    def at(m, off):
        return starts[m] + Fraction(off)

    spans = []
    for i, st in enumerate(states):
        begin = at(st["measure"], st["off"])
        end = at(states[i + 1]["measure"], states[i + 1]["off"]) if i + 1 < len(states) else None
        spans.append((begin, end))
    los, his = [], []
    for st, (begin, end) in zip(states, spans):
        e = st["parsed"]["extent"]
        lo_id, hi_id = tuple(e["lower"]), tuple(e["upper"])
        found = {}
        for n in part["notes"]:
            if n["rest"] or not n["melo"] or not n["pitch"]:
                continue
            t = at(n["m"], n["off"])
            if t + Fraction(n['dur']) <= begin or (end is not None and t >= end):
                continue
            # An onset identity remains usable across a mode-only boundary.
            # A reference change needs a fresh Kernel projection; never join
            # an earlier coordinate to a later frame merely by equal numbers.
            if t < begin and any(t < key_at <= begin for key_at in key_times):
                continue
            found.setdefault(tuple(n["melo"]), tuple(n["pitch"]))
        if projections:
            matches = [p for p in projections[0]['states']
                       if Fraction(p['at']['numerator'], p['at']['denominator']) * 4 == begin]
            if len(matches) != 1:
                raise ValueError('Kernel extent projection does not identify the exact state time')
            projection = matches[0]
            for bound, identity in (('lower', lo_id), ('upper', hi_id)):
                point = projection['extent'][bound]
                if (point['nPer'], point['nGen']) != identity:
                    raise ValueError('Kernel extent projection differs from the encoded extent')
                p = projection['pitches'][bound]
                value = (p['step'], p['alter'], p['octave'])
                if identity in found and (found[identity][0], found[identity][1] or 0, found[identity][2]) != value:
                    raise ValueError('Kernel extent projection differs from the identified source note')
                found[identity] = value
        if lo_id not in found or hi_id not in found:
            return None
        los.append(found[lo_id])
        his.append(found[hi_id])
    return min(los, key=pitch_height), max(his, key=pitch_height)

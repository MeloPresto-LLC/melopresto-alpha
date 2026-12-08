# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Trail-token serialization for the v0.1 trail grammar (gate 7).

Canonical grammar (section 9 of MeloPresto_Chord_Naming.md in chord_research,
mirrored in research/tims_to_melopresto/downstream-interpretation-contract.md):

    trail := token { "·" token }
    token := [ flip "@" ] chordname
    flip  := ("P" | "L" | "R")+        (read first-applied-left)

Station chordnames use the local-frame 35-class field Fu..Tw: cells render
as `Xx:Do5` (major shape) or `Xx:La5` (minor shape); 4-27 sevenths as
`Xx:So7` (dominant shape) or `Xx:Ti7` (half-diminished shape); the two
edge-pair sevenths as `Xx:Re7` (minor-seventh shape) or `Xx:Do7`
(major-seventh shape); the both-thirds P-pair as `Xx:Do5+Yy`; corridor
stacks inline by their MeloPresto stack names `Xx:m3³` and `Xx:M3²`; and
non-tertian point-sets by their rule-17 documented-nonfunctional spelling
`?@notelist`, bass first then ascending generic degree. Operator-silent
stations (corridors, point-sets, any move the P/L/R algebra does not
describe) render a bare chordname.

The renderer asserts a flip word only when the shortest P/L/R route between
sounding cells is UNIQUE and at most three flips long (single edge-flips
always; compounds such as the hexatonic pole's PLP when unambiguous);
everything else stays flip-silent, because a multi-letter word asserts a
specific route through silent intermediate cells. The parser accepts any
flip word and preserves it verbatim, so parse-render-parse is byte-exact.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Optional, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.trail_probe import Cell, cell_tones
from tools.tims_to_melo.trail_probe import _segment_flanks
from tools.tims_to_melo.trail_probe_v2 import (
    StateV2,
    TrailV2Result,
    classify_trail_v2,
    flip_words,
)

SEPARATOR = " · "

#: Canon 9.3: a flip word is UPPERCASE, always (owner correction 2026-08-11).
#: At a seventh boundary (canon 9.3a) the word is measured between the
#: ruling-16a stand-in triads, and the seventh-shaped station name is itself
#: the visible signal of that. Between two sevenths (canon 9.3b) the slot
#: carries a Childs 1998 operation, spelled letter-dot-heldpair-movingpair in
#: the kernel's interval names: F.m3M3, T.m5M5. The dot is load-bearing — a
#: chord name never contains one, so such a token cannot be misread as a chord.
_FLIP_RE = re.compile(r"^([PLR]+|[FT]\.(?:m3|M3|m5|M5|m7){2})@(.*)$")

#: Canon 9.3c: the enharmonic equals standing alone between two stations —
#: `Re=Mu` for one respelled tone, bare `=` where several respell at once.
_CROSSING_RE = re.compile(r"^(?:=|[A-Z][a-z]=[A-Z][a-z])$")


def _crossing_text(respellings: list) -> str:
    from tools.chord_normalizer import tables

    if len(respellings) == 1:
        a, b = respellings[0]
        return f"{tables.extended_class_name(a)}={tables.extended_class_name(b)}"
    return "="

#: Canon 9.3b token spellings, keyed by the internal Childs label. The
#: interval names are the kernel's canonical labels (melo-intervals): the
#: traditional perfect fifth is M5 in MeloPresto, and no perfect-quality name
#: exists outside unison and octave. Held pair first, moving pair second.
#: F = Flip (quality-changing inversion, self-inverse); T = Transposition
#: (quality-preserving). Owner rulings of 2026-08-11: the kind letters replace
#: Childs's S/C direction letters, and localize per edition like every verbal
#: element (the German edition renders W/T).
CHILDS_TOKEN_SPELLING = {
    "S23": "F.m7m3", "S32": "F.m3m7", "S34": "F.m3M3", "S43": "F.M3m3",
    "S56": "F.M5m5", "S65": "F.m5M5",
    "C32": "T.m3m7", "C34": "T.m3M3", "C65": "T.m5M5",
}

class TrailTokenError(ValueError):
    """A trail string the token grammar refuses."""


@dataclass(frozen=True)
class ParsedStation:
    flip: str
    name: str
    kind: str
    tones: tuple
    cells: tuple
    rep: int
    #: Canon 9.3c: the signed d2 crossing on the separator BEFORE this
    #: station, as its token text ("-d2", "+d2", "-2d2"), or "".
    crossing: str = ""


@dataclass
class ParsedTrail:
    stations: list


def _strict_syllable(ngen: int) -> str:
    if not tables.in_extended_scope(ngen):
        raise TrailTokenError(
            f"station tone nGen {ngen} lies outside the 35-class field Fu..Tw"
        )
    return tables.extended_class_name(ngen)


def _applied(base: str, shape: str) -> str:
    """The ordinary chord name of `shape` applied to `base`: the base is
    written only when the stack does not start on its own shape root."""
    return shape if shape.startswith(base) and shape[len(base):len(base) + 1].isdigit() else f"{base}:{shape}"


def _pointset_name(tones: Sequence[int], bass: Optional[int]) -> str:
    from tools.chord_normalizer.construct import documented_unknown_name

    for tone in tones:
        _strict_syllable(tone)
    first = bass if bass in tones else list(tones)[0]
    return documented_unknown_name(first, tones)


def _both_thirds_name(root: int) -> str:
    """The P-pair station: the major shape on `root` with the minor third added,
    named by the Kernel with the shape root Do stated."""
    from tools.chord_normalizer.normalize import ChordInput, FunctionalStatement, Named, normalize

    tones = sorted(cell_tones((root, "maj")) | cell_tones((root, "min")))
    result = normalize(ChordInput(notes_ngen=tones, mode="Do-mode", analytical_root_ngen=root,
                                  function=FunctionalStatement(shape_root="Do")))
    if not isinstance(result, Named):
        raise TrailTokenError(f"the both-thirds pair on {_strict_syllable(root)} has no chord name: {result}")
    return result.name


def station_name(state: StateV2, bass: Optional[int] = None) -> str:
    """The canonical local-frame chordname for one fitted station."""
    if state.kind == "cell":
        root, quality = state.cells[0]
        shape = "Do5" if quality == "maj" else "La5"
        return _applied(_strict_syllable(root), shape)
    if state.kind == "seventh":
        shape = "So7" if state.seventh == "dom" else "Ti7"
        return _applied(_strict_syllable(state.rep), shape)
    if state.kind == "pair":
        maj_cell = next(cell for cell in state.cells if cell[1] == "maj")
        min_cell = next(cell for cell in state.cells if cell[1] == "min")
        delta = min_cell[0] - maj_cell[0]
        if delta == 3:  # R-pair: the minor-seventh shape, rooted on the minor cell
            return _applied(_strict_syllable(min_cell[0]), "Re7")
        if delta == 4:  # L-pair: the major-seventh shape, rooted on the major cell
            return _applied(_strict_syllable(maj_cell[0]), "Do7")
        if delta == 0:  # P-pair: both thirds sound; major shape plus adjunct
            return _both_thirds_name(maj_cell[0])
        raise TrailTokenError(f"unrecognized pair station {state.cells!r}")
    if state.kind == "segment":
        low = min(state.tones)
        high = max(state.tones)
        if set(state.tones) == {high, high - 3, high - 6, high - 9}:
            return f"{_strict_syllable(high)}:m3³"
        if set(state.tones) == {low, low + 4, low + 8}:
            return f"{_strict_syllable(low)}:M3²"
        raise TrailTokenError(f"unrecognized stack station {state.tones!r}")
    if state.kind == "pointset":
        return _pointset_name(state.tones, bass)
    raise TrailTokenError(f"unrecognized station kind {state.kind!r}")


def _derived_flip(previous: StateV2, state: StateV2) -> str:
    if state.operator_silent:
        return ""
    kinds = (previous.kind, state.kind)
    if kinds == ("cell", "cell"):
        if previous.cells[0] == state.cells[0]:
            return ""
        words = flip_words(previous.cells[0], state.cells[0], max_len=3)
        if len(words) == 1:
            return words[0]
        return ""
    # Canon 9.3a: exactly one seventh station -> the unique route between the
    # ruling-16a stand-ins, uppercase like every flip (owner correction,
    # 2026-08-11); the seventh station name is itself the stand-in signal.
    if sorted(kinds) == ["cell", "seventh"]:
        if previous.cells[0] == state.cells[0]:
            return ""
        words = flip_words(previous.cells[0], state.cells[0], max_len=3)
        if len(words) == 1 and words[0]:
            return words[0]
    # Canon 9.3b: two seventh stations -> the unique Childs operation, spelled
    # with the kernel's interval names.
    if kinds == ("seventh", "seventh"):
        from tools.tims_to_melo.trail_probe_v2 import childs_label

        label = childs_label(previous, state)
        if label is not None:
            return CHILDS_TOKEN_SPELLING[label]
    return ""


def render_trail(trail) -> str:
    """Serialize a fit result or a parsed trail to its canonical string."""
    if hasattr(trail, "stations"):  # a ParsedTrail (duck-typed: survives -m runs)
        tokens = [
            (station.crossing, station.flip, station.name)
            for station in trail.stations
        ]
    elif hasattr(trail, "states"):  # a TrailV2Result
        from tools.tims_to_melo.trail_probe_v2 import fold_respellings

        tokens = []
        previous = None
        for index, state in enumerate(trail.states):
            bass = (
                trail.observations[index].bass
                if index < len(trail.observations)
                else None
            )
            flip = _derived_flip(previous, state) if previous is not None else ""
            respelled = (
                fold_respellings(previous, state) if previous is not None else []
            )
            crossing = _crossing_text(respelled) if respelled else ""
            tokens.append((crossing, flip, station_name(state, bass)))
            previous = state
    else:
        raise TrailTokenError(f"cannot render {type(trail).__name__}")
    pieces = []
    for crossing, flip, name in tokens:
        if crossing:
            pieces.append(crossing)
        pieces.append(f"{flip}@{name}" if flip else name)
    return SEPARATOR.join(pieces)


def _parse_chordname(name: str, flip: str) -> ParsedStation:
    """Read one station token. A station is an ordinary chord name (`La5`,
    `Mi:Do5`); the Kernel reads it, and the station kind is taken from the
    structure the Kernel read."""
    from tools.chord_normalizer import construct, grammar

    try:
        chord = grammar.parse(name)
        tones = tuple(sorted(construct.realize(chord).stack))
    except (grammar.ChordNameError, construct.ConstructionError) as error:
        raise TrailTokenError(f"station name {name!r}: {error}") from None
    shape = chord.identity
    if isinstance(shape, grammar.NonfunctionalSpelling):
        return ParsedStation(flip=flip, name=name, kind="pointset", tones=tones, cells=(),
                             rep=tones[len(tones) // 2])
    if isinstance(shape, grammar.SymmetricIdentity):
        base = tables.extended_class_ngen(chord.application_base)
        if (shape.interval, shape.count) in (("m3", 3), ("M3", 2)) and chord.bass is None:
            return ParsedStation(flip, name, "segment", tones, _segment_flanks(tones), base)
        raise TrailTokenError(f"unrecognized station identity in {name!r}")
    base = tables.extended_class_ngen(chord.application_base or shape.shape_root)
    form = (shape.shape_root, shape.numeral, len(shape.tail))
    if chord.bass is not None or chord.analytical_root is not None or not chord.analytical_root_sounded:
        raise TrailTokenError(f"unrecognized station identity in {name!r}")
    if form == ("Do", 5, 0):
        return ParsedStation(flip, name, "cell", tones, ((base, "maj"),), base)
    if form == ("La", 5, 0):
        return ParsedStation(flip, name, "cell", tones, ((base, "min"),), base)
    if form == ("So", 7, 0):
        return ParsedStation(flip, name, "seventh", tones, ((base, "maj"),), base)
    if form == ("Ti", 7, 0):
        return ParsedStation(flip, name, "seventh", tones, ((base - 3, "min"),), base)
    if form == ("Re", 7, 0):
        return ParsedStation(flip, name, "pair", tones, ((base - 3, "maj"), (base, "min")), base)
    if form == ("Do", 7, 0):
        return ParsedStation(flip, name, "pair", tones, ((base, "maj"), (base + 4, "min")), base)
    if form == ("Do", 5, 1):
        cells = ((base, "maj"), (base, "min"))
        if tones != tuple(sorted(cell_tones(cells[0]) | cell_tones(cells[1]))):
            raise TrailTokenError(f"a both-thirds pair adjoins the minor third: {name!r}")
        return ParsedStation(flip, name, "pair", tones, cells, base)
    raise TrailTokenError(f"unrecognized station identity in {name!r}")


def parse_trail(text: str) -> ParsedTrail:
    """Parse a trail string back to stations, flip words, and silences."""
    if not text or not text.strip():
        raise TrailTokenError("an empty trail has no stations")
    stations = []
    pending_crossing = ""
    for raw in text.split("·"):
        token = raw.strip()
        if not token:
            raise TrailTokenError(f"empty token in trail {text!r}")
        if _CROSSING_RE.match(token):
            if pending_crossing or not stations and False:
                raise TrailTokenError(f"stray crossing in trail {text!r}")
            pending_crossing = token
            continue
        match = _FLIP_RE.match(token)
        if match:
            flip, name = match.group(1), match.group(2)
        else:
            flip, name = "", token
        station = _parse_chordname(name, flip)
        if pending_crossing:
            import dataclasses as _dc

            station = _dc.replace(station, crossing=pending_crossing)
            pending_crossing = ""
        stations.append(station)
    if pending_crossing:
        raise TrailTokenError(f"trailing crossing in trail {text!r}")
    return ParsedTrail(stations=stations)


def classify_parsed(
    parsed: ParsedTrail,
    anchor_start: Optional[Cell] = None,
    anchor_end: Optional[Cell] = None,
) -> dict:
    """The classification inputs carried by a parsed trail, plus mode parity."""
    states = [
        StateV2(
            kind=station.kind,
            cells=station.cells,
            tones=station.tones,
            rep=station.rep,
            label=station.name,
            operator_silent=station.kind in ("segment", "pointset"),
        )
        for station in parsed.stations
    ]
    classification = classify_trail_v2(states, anchor_start, anchor_end)

    def _mode(station: ParsedStation) -> Optional[str]:
        if station.kind == "cell":
            return station.cells[0][1]
        return None

    first_mode = _mode(parsed.stations[0])
    last_mode = _mode(parsed.stations[-1])
    if first_mode is None or last_mode is None:
        parity = None
    else:
        parity = "same" if first_mode == last_mode else "flipped"
    classification["mode_parity"] = parity
    classification["checksum"] = {
        "net_displacement_fifths": classification["net_displacement"],
        "mode_parity": parity,
    }
    return classification

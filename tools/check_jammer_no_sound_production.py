#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""MeloPresto Jammer's own engine library holds no sound production.

MeloPresto Jammer's engine (`libmelopresto_jammer_engine.so`, the crate at
`sdk/examples/melopresto-jammer-kotlin/engine`) states notes, tunings and
records, and plays a hosted synthesizer's frames; the sound itself is made by
a synthesizer in another process (MeloPresto Synth, the AAP (Audio Plugins For
Android) plug-in in process `:synth`, or a third-party one). This check proves
it from the linked library, not from the absence of a call in the source:

- `build`: builds the engine library for each ABI (Application Binary
  Interface: `arm64-v8a`, `armeabi-v7a`) in release with a linker map, into the
  folder the app packages from, and checks each. The app's Gradle build runs
  this for every variant and ABI, stating the cargo command itself, so no
  package is assembled from a library that was not checked.
- `check`: checks one linker map and the library it was written with.
- `apk`: checks a built package, an APK (Android application package) or an
  app bundle: of its native libraries, only MeloPresto Synth's plug-in library
  holds sound production.

With no command it builds and checks the release library for both ABIs in a
folder of its own under `Libraries/melo/target`.

The map checked is the map of the library checked. The linker writes the map
only when it links, and cargo links only when something changed. So the map
is kept beside cargo's own output, in cargo's target directory, under a name
of its own for each ABI and each variant; nothing here ever deletes it, and
a `clean` of the app's build does not reach it. Whether or not cargo linked,
the map is then held to the library by content: every loaded section of the
library must be in the map at the same address and size, and every symbol the
library exports must be in the map at the same address. A library with no map
that matches is linked again, once (its copies in cargo's target directory
are removed, which makes cargo link); if its map still does not match, it
fails.

What counts as sound production. The Kernel's sound-production component and
everything it renders with: `ModalEngine` (the wrapper in `melo-api` and the
one in `melo-sound`), `ModalCore`, `ModalVoice`, the reverb `Freeverb`, the
call `render_stereo`, and anything of the crates `dt-synth` and `dt-sound`.
The list was derived by measurement: `SOUND_PRODUCTION_SYMBOLS` below holds
the 73 symbols the engine library had at commit 2c486844, while it still
rendered, that a library using the same fact functions of `melo-api`,
`melo-uniffi` and `melo-realtime-session` without naming `ModalEngine` does not
have. `FORBIDDEN_IDENTIFIERS` is the general rule those 73 are instances of; a
symbol is refused when it holds one of the identifiers or is one of the 73.

The lesson click is the one sound the engine makes itself (a short burst
computed in `engine/src/lesson_click.rs`); it uses nothing of the sound
library and nothing here names it.

A second test, independent of the first. The first test knows sound
production by name. The second knows what may stay. In the kept code and
named data of every object file, each path of the crate `melo-sound` that a
section's name holds must be a whole entry of a short stated list
(`KEPT_MELO_SOUND`: the three readers of MeloPresto Sound, temperament and
sound-library text, the types those files are read into, one method of one
of them, a few facts of tuning and the Blue Axis, and error wording), or
serde's reader of a listed file type; and in melo-sound's own object files
every other crate named must be library code (`KEPT_LIBRARY_CRATES`).
Anything else fails until someone adds it to the list with its reason. A
method of a listed type is not allowed by the type, and no entry is a prefix;
a trait's code for a listed type is allowed only for a listed trait
(`KEPT_MELO_SOUND_TRAITS`).

What the two tests prove, and what they cannot see. They read the names the
linker map gives each kept section, and the library's symbol table. They
prove that no kept section and no symbol is named as sound production, that
no kept section comes from an object file of `dt-synth` or `dt-sound`, and
that every kept section whose name holds something of `melo-sound` holds
only what the list allows.

They cannot see two things. First, code that the compiler placed inside a
function of another name: a function inlined into its caller is part of the
caller's section and carries the caller's name. Second, an instance of
generic library code. In the spelling this build gives its symbols, a
generic function's name holds its own path and not the types it was made
for (only drop glue prints them). So `Vec::push` or `Iterator::fold` made
for a type or a closure of the sound-production component would be named
with `core` or `alloc` alone, would pass the second test as library code,
and would not be seen by the first. That is a limit of this check, stated
plainly: the check does not prove the absence of such an instance.

What narrows the limit. The object files of `dt-synth` and `dt-sound`
contribute zero bytes of code and data, measured on every build, so no
function of theirs that was compiled on its own is in the library. And on
2026-11-25 the library was built once, by hand, with the other symbol
spelling (`-C symbol-mangling-version=v0`), in which a generic instance's
name does hold its types: of every kept section of that build, none of code
and none of data held a sound-production name; only exception tables of
dropped functions did (the record is in the evidence folder of this work,
`receipts/round4/item2_v0_symbol_names_experiment.txt`). That build is not
the shipped one (the other spelling changes the code: 1,592 bytes less of
`.text`), so it shows what these sources build, not what this file checks
each time. The engine's own source test is the standing guard on the
sources: it refuses any source file of the engine that names the
sound-production component outside its tests.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import zipfile
from collections import defaultdict
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
WORKSPACE = REPO / "Libraries" / "melo"
JAMMER = REPO / "sdk" / "examples" / "melopresto-jammer-kotlin"
ENGINE_LIBRARY = "libmelopresto_jammer_engine.so"
SYNTH_LIBRARY = "libmelopresto_synth_aap.so"
ABIS = ("arm64-v8a", "armeabi-v7a")

TRIPLES = {"arm64-v8a": "aarch64-linux-android", "armeabi-v7a": "armv7-linux-androideabi"}

# What may be kept of the crate melo-sound, each with why it is no sound production. Derived on
# 2026-11-25 from the linker maps of the release and the debug engine library for both ABIs: every
# path of `melo_sound` that a kept code or named data section of any object names, each then read
# in `Libraries/melo/crates/melo-sound/src/lib.rs`. Each entry is a whole path below `melo_sound::`
# (a function, a table, a type, or a type's method): a method of a listed type is not allowed
# unless the method is listed, and no entry is a prefix. Code that serde's derive writes for a
# listed file type lies in an unnamed module (`melo_sound::_`); see `_UNNAMED_READER`.
KEPT_MELO_SOUND = {
    "read_melo_sound_str": "reads a MeloPresto Sound from its text: file reading",
    "read_temperament_str": "reads a temperament from its text: file reading",
    "read_sound_library_text": "reads the sound library's text into its sounds, bodies and temperaments: file reading",
    "first_number_list": "finds a list of numbers in a MeloPresto Sound's JSON, for a reader's refusal message",
    "prime_limit_codes_text": "the wording of the prime-limit codes in a reader's refusal message",
    "MeloSoundError": "the readers' error type and its wording",
    "MeloSoundDiagnostic": "one finding of a reader about a file, carried in the error: data",
    "note_frequency": "a fact: the frequency of a note under a stated tuning",
    "sounding_frequency": "a fact: a note's frequency bent by the Blue Axis",
    "blues_blue_axis_is_blue_class": "a fact of the Blue Axis: which note-classes are Blue Notes",
    "blues_blue_axis_alignment_positions": "a fact of the Blue Axis: where the just landings are",
    "BLUES_BLUE_AXIS": "the table of those Blue Axis facts", "BLUES_BLUE_AXIS_MAPS": "the table of the Blue Axis's just landings",
    # The types a MeloPresto Sound or temperament file is read into (the fields of the file): data, no processing.
    "MeloSound": "file type: a MeloPresto Sound", "Meta": "file type: a sound's name and description", "Rights": "file type: a sound's licence",
    "Tuning": "file type: a sound's tuning", "ToneDiamond": "file type: a sound's Tone Diamond point", "Temperament": "file type: a temperament",
    "Temperament::ji_map": "a fact: a temperament's just-intonation map, read from its file's numbers",
    "Range3": "file type: three numbers of a temperament", "Generator": "file type: a temperament's generator", "Partials": "file type: a temperament's partials",
    "Exciter": "file type: the exciter's settings", "Pluck": "file type: pluck settings", "Impact": "file type: impact settings", "Continuous": "file type: continuous-exciter settings",
    "Adsr4": "file type: four envelope numbers", "ResonatorParams": "file type: the resonator's settings", "BodyRef": "file type: the name of a body",
    "Reverb": "file type: reverb settings", "Vibrato": "file type: vibrato settings", "Fx": "file type: the effects' settings", "GlobalParams": "file type: a sound's level",
    "Expression": "file type: a sound's expression settings", "ArousalExpression": "file type: arousal settings", "DynamicsExpression": "file type: dynamics settings",
    "PeriodicIntensityExpression": "file type: vibrato and tremolo intensity settings",
}
# A trait's code for a listed type (`<melo_sound::<type> as <trait>>::<method>`) is allowed only for
# these traits: the ones a melo-sound type has code for in the library today. The type's entry in
# the list above does not allow it.
KEPT_MELO_SOUND_TRAITS = {
    "core::fmt::Display": "the wording of a value as text; in the library today, the readers' error alone",
}
_AS_TRAIT = re.compile(r"<melo_sound::([A-Za-z0-9_]+(?:::[A-Za-z0-9_]+)*) as ([A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*)")
# The one thing allowed in melo-sound's unnamed module: the reader serde's derive writes for a file
# type, `<impl serde::de::Deserialize for melo_sound::<type>>`. The type it names is held to the
# list like any other path.
_UNNAMED_READER = re.compile(r"melo_sound::_::<impl serde(?:_core)?::de::Deserialize(?:<[^<>]*>)? for melo_sound::[A-Za-z0-9_]+>")
# Library code that melo-sound's object files hold instances of: memory, collections and JSON reading.
KEPT_LIBRARY_CRATES = ("core", "alloc", "std", "serde", "serde_core", "serde_json", "hashbrown")

FORBIDDEN_IDENTIFIERS = ("ModalEngine", "ModalCore", "ModalVoice", "Freeverb", "render_stereo", "dt_synth", "dt_sound")
FORBIDDEN_CRATES = ("dt_synth", "dt_sound")

# The 73 symbols, without their hashes; see the module's header for how they were found.
SOUND_PRODUCTION_SYMBOLS = frozenset(
    """
core::ptr::drop_in_place<alloc::vec::Vec<dt_sound::Allpass>>
core::ptr::drop_in_place<alloc::vec::Vec<dt_sound::Comb>>
core::ptr::drop_in_place<dt_sound::Freeverb>
core::ptr::drop_in_place<dt_sound::ModalCore>
core::ptr::drop_in_place<melo_api::ModalEngine>
core::ptr::drop_in_place<melo_sound::ModalEngine>
dt_sound::Freeverb::new
dt_sound::ModalCore::has_voice
dt_sound::ModalCore::load_body
dt_sound::ModalCore::new
dt_sound::ModalCore::release
dt_sound::ModalCore::release_all
dt_sound::ModalCore::render
dt_sound::ModalCore::retune
dt_sound::ModalCore::set_sample_rate
dt_sound::ModalCore::start_voice
dt_synth::Bank<_>::advance_activity
dt_synth::Bank<_>::load
dt_synth::ModalVoice::release
dt_synth::ModalVoice::start
dt_synth::ModalVoice::tick
dt_synth::ModalVoice::update_modes
melo_api::ModalEngine::all_off
melo_api::ModalEngine::apply_prepared_numeric_tuning
melo_api::ModalEngine::from_library_text
melo_api::ModalEngine::note_off_2032_auto
melo_api::ModalEngine::note_on_2032_auto
melo_api::ModalEngine::prime_limit
melo_api::ModalEngine::realtime_tuning_snapshot
melo_api::ModalEngine::render_stereo
melo_api::ModalEngine::set_arousal
melo_api::ModalEngine::set_blue_axis
melo_api::ModalEngine::set_instrument
melo_api::ModalEngine::set_master
melo_api::ModalEngine::set_motion_vibrato_intensity
melo_api::ModalEngine::set_sample_rate
melo_api::ModalEngine::set_tremolo_intensity
melo_sound::ModalEngine::active_arousal
melo_sound::ModalEngine::all_off
melo_sound::ModalEngine::apply_arousal_expression
melo_sound::ModalEngine::apply_prepared_numeric_tuning
melo_sound::ModalEngine::current_sound_res
melo_sound::ModalEngine::from_parts
melo_sound::ModalEngine::note_off_2032
melo_sound::ModalEngine::note_on_2032
melo_sound::ModalEngine::note_on_2032_with_sounding_pitch
melo_sound::ModalEngine::note_on_key
melo_sound::ModalEngine::prime_limit
melo_sound::ModalEngine::rebuild_body
melo_sound::ModalEngine::refresh_active_dtf0_voices
melo_sound::ModalEngine::render
melo_sound::ModalEngine::render_with_input
melo_sound::ModalEngine::reset_expression_bases
melo_sound::ModalEngine::set_arousal
melo_sound::ModalEngine::set_blue_axis
melo_sound::ModalEngine::set_instrument
melo_sound::ModalEngine::set_motion_vibrato_intensity
melo_sound::ModalEngine::set_prime_limit
melo_sound::ModalEngine::set_sample_rate
melo_sound::ModalEngine::set_tone_diamond
melo_sound::ModalEngine::set_tremolo_intensity
melo_sound::ModalEngine::set_tuning_generator_cents
melo_sound::ModalEngine::set_tuning_period_cents
melo_sound::ModalEngine::set_tuning_reference_tone
melo_sound::ModalEngine::set_tuning_snapshot
melo_sound::ModalEngine::set_tuning_temperament
melo_sound::ModalEngine::temperament_with_exact_definition
melo_sound::ModalEngine::tone_diamond_x
melo_sound::ModalEngine::tone_diamond_y
melo_sound::ModalEngine::tuning_generator_cents
melo_sound::ModalEngine::tuning_period_cents
melo_sound::ModalEngine::tuning_reference_tone
melo_sound::ModalEngine::update_string_voices
""".split("\n")
) - {""}

# One line of an lld linker map: VMA, LMA, size, alignment, then the output
# section (no indent), an input section (8 spaces) or a symbol (16 spaces).
_MAP_LINE = re.compile(r"^\s*([0-9a-f]+)\s+([0-9a-f]+)\s+([0-9a-f]+)\s+(\d+) ( *)(\S.*)$")
_INPUT = re.compile(r"^(.*?):\((.*)\)$")
_RLIB = re.compile(r"/lib([A-Za-z0-9_]+?)(?:-[0-9a-f]{16})?\.rlib\(")
_OWN_OBJECT = re.compile(r"/deps/([A-Za-z0-9_]+)\.[A-Za-z0-9_]+\.[0-9a-z]+-cgu")
_HASH = re.compile(r"::h[0-9a-f]{16}$")
_ESCAPES = {"LT": "<", "GT": ">", "LP": "(", "RP": ")", "C": ",", "RF": "&", "BP": "*", "SP": "@", "u20": " ", "u27": "'", "u5b": "[", "u5d": "]", "u7b": "{", "u7d": "}", "u3b": ";", "u2b": "+", "u22": '"'}


def demangle_rust(symbol: str) -> str:
    """The path of a Rust symbol mangled as `_ZN…E`, without its hash; others as they are."""
    symbol = re.sub(r"\.llvm\.\d+$", "", symbol)
    if not symbol.startswith("_ZN"):
        return symbol
    at, parts = 3, []
    while at < len(symbol) and symbol[at].isdigit():
        end = at
        while end < len(symbol) and symbol[end].isdigit():
            end += 1
        length = int(symbol[at:end])
        parts.append(symbol[end : end + length])
        at = end + length
    if parts and re.fullmatch(r"h[0-9a-f]{16}", parts[-1]):
        parts.pop()
    readable = []
    for part in parts:
        part = re.sub(r"\$([A-Za-z0-9]+)\$", lambda found: _ESCAPES.get(found.group(1), found.group(0)), part)
        part = part.replace("..", "::")
        readable.append(part[1:] if part.startswith("_<") else part)
    return "::".join(readable)


def forbidden(name: str) -> bool:
    """Whether `name` (a symbol or a section name, mangled or not) is sound production."""
    if any(identifier in name for identifier in FORBIDDEN_IDENTIFIERS):
        return True
    path = _HASH.sub("", re.sub(r" \(\.llvm\.\d+\)$", "", name.strip()))
    return path in SOUND_PRODUCTION_SYMBOLS or demangle_rust(name.strip()) in SOUND_PRODUCTION_SYMBOLS


def object_crate(path: str) -> str:
    found = _RLIB.search(path)
    if found:
        return found.group(1)
    found = _OWN_OBJECT.search(path)
    if found:
        return found.group(1) + " (the library's own code)"
    if path.startswith("<internal>") or "/ndk/" in path or "crt" in Path(path.split("(")[0]).name:
        return "linker and NDK"
    found = re.search(r"/lib([A-Za-z0-9_+]+)\.a\(", path)
    return "native " + found.group(1) if found else "other"


def section_class(output_section: str) -> str:
    if output_section.startswith(".text"):
        return "code"
    if output_section.startswith(".gcc_except_table"):
        return "exception_tables"
    if output_section.startswith((".eh_frame", ".ARM.ex")):
        return "unwind_tables"
    if output_section.startswith((".rodata", ".data.rel.ro")):
        return "constant_data"
    if output_section.startswith((".data", ".bss", ".tdata", ".tbss", ".init_array", ".fini_array", ".got")):
        return "data"
    return "other"


def read_map(text: str):
    """Yields (class, size, object path, section name, symbols) for every kept input section."""
    output_section, current = None, None
    for line in text.splitlines():
        found = _MAP_LINE.match(line)
        if not found:
            continue
        size, indent, rest = int(found.group(3), 16), len(found.group(5)), found.group(6)
        if indent == 0:
            if current:
                yield current
                current = None
            output_section = rest.strip()
        elif indent == 8:
            if current:
                yield current
                current = None
            entry = _INPUT.match(rest.strip())
            if entry and output_section is not None:
                current = (section_class(output_section), size, entry.group(1), entry.group(2), [])
        elif indent >= 16 and current:
            current[4].append(rest.strip())
    if current:
        yield current


def check_map(text: str):
    """Returns (violations, exception-table remnants, per-crate byte table) for a linker map."""
    violations, remnants = [], []
    table: dict[str, dict[str, int]] = defaultdict(lambda: defaultdict(int))
    for kind, size, path, section, symbols in read_map(text):
        if size == 0:
            continue
        crate = object_crate(path)
        table[crate][kind] += size
        named = forbidden(section) or any(forbidden(symbol) for symbol in symbols)
        from_forbidden_crate = crate in FORBIDDEN_CRATES
        if not (named or from_forbidden_crate):
            continue
        what = f"{size} bytes of {kind.replace('_', ' ')} from {crate}: {demangle_rust(section.split('.', 2)[-1]) if '_ZN' in section else section}"
        if kind in ("exception_tables", "unwind_tables"):
            remnants.append(what)
        else:
            violations.append(what)
    return violations, remnants, table


# A path of two or more names (`crate::module::item`) that is not the continuation of another.
_PATH = re.compile(r"(?<![:A-Za-z0-9_])[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)+")
_SECTION_PREFIXES = (".text.unlikely.", ".text.startup.", ".text.", ".rodata.", ".data.rel.ro.", ".data.", ".bss.", ".tdata.", ".tbss.")
# A crate named in Rust's `_R…` spelling: `C`, an optional disambiguator, then the name with its length.
_R_CRATE = re.compile(r"C(?:s[0-9A-Za-z]*_)?(\d+)_?([A-Za-z_][A-Za-z0-9_]*)")


def _melo_sound_path(names: list[str]) -> str:
    """The path below `melo_sound::`, without the hash a function's name ends in."""
    return "::".join(name for name in names[1:] if not re.fullmatch(r"h[0-9a-f]{16}", name))


def kept_melo_sound_violations(text: str) -> list[str]:
    """What the linker kept of melo-sound that `KEPT_MELO_SOUND` does not allow.

    Deny by default, in two parts. First, every kept code section and every kept data section that
    has a name, in the object files of any crate: each path of melo-sound its name holds must be a
    whole entry of `KEPT_MELO_SOUND` (or serde's reader of a listed file type in melo-sound's unnamed
    module). So an instance of generic code, or a conversion, compiled into another crate's object
    is read too, as far as its name says what of melo-sound it is. Second, in melo-sound's own
    object files, each other crate a name holds must be one of `KEPT_LIBRARY_CRATES`. A name that
    cannot be read is refused. Unnamed constants (`anon.<hash>.<n>`: text and tables with no symbol)
    have no path and are not read here; the first test counts their bytes.

    What this cannot see: code of melo-sound (or of any crate) that the compiler placed inside a
    function of another crate without leaving its name, which is what inlining does. The section
    then carries the outer function's name alone. See the module's header for why the claim holds
    all the same.
    """
    violations = []
    for kind, size, path, section, _symbols in read_map(text):
        crate = object_crate(path)
        own = crate == "melo_sound"
        if size == 0 or kind not in ("code", "constant_data", "data") or not (own or "melo_sound" in section):
            continue
        raw = section
        for prefix in _SECTION_PREFIXES:
            if raw.startswith(prefix):
                raw = raw[len(prefix):]
                break
        raw = re.sub(r"\.llvm\.\d+$", "", raw)
        # A function's cold part (`unlikely.`) and a jump table of a function (`.Lswitch.table.<function>.<n>`) are read by the function's name.
        if "_ZN" in raw:
            raw = re.sub(r"\.\d+$", "", raw[raw.index("_ZN"):])
        elif "_R" in raw and raw.startswith(("unlikely.", ".Lswitch.table.")):
            raw = re.sub(r"\.\d+$", "", raw[raw.index("_R"):])
        if re.fullmatch(r"\.?L?anon\.[0-9a-f]+\.\d+", raw) or raw in (".rodata", ".data", ".bss", ".text") or raw.startswith((".rodata.cst", ".rodata.str")):
            continue
        problems = []
        if raw.startswith("_ZN"):
            name = demangle_rust(raw)
            unnamed_reader = bool(_UNNAMED_READER.search(name))
            for of_type, trait in _AS_TRAIT.findall(name):
                if trait not in KEPT_MELO_SOUND_TRAITS:
                    problems.append(f"melo_sound::{of_type} as {trait}: code of a trait that is not in the list of traits allowed for a melo-sound type")
            for found in _PATH.findall(name):
                names = found.split("::")
                if names[0] == "melo_sound":
                    below = _melo_sound_path(names)
                    if below == "_" or below.startswith("_::"):
                        if below != "_" or not unnamed_reader:
                            problems.append(f"melo_sound::{below} is in melo-sound's unnamed module and is not serde's reader of a file type")
                    elif below not in KEPT_MELO_SOUND:
                        problems.append(f"melo_sound::{below} is not in the list of what may be kept")
                elif own and names[0] not in KEPT_LIBRARY_CRATES:
                    problems.append(f"it names the crate {names[0]}")
        elif raw.startswith("_R"):
            name = raw
            crates = set()
            for length, rest in _R_CRATE.findall(raw):
                crates.add(rest[: int(length)])
            if not crates and own:
                problems.append("its name cannot be read")
            for found_crate in sorted(crates):
                if found_crate == "melo_sound":
                    problems.append("it is an item of melo_sound in a spelling this check does not read")
                elif own and found_crate not in KEPT_LIBRARY_CRATES:
                    problems.append(f"it names the crate {found_crate}")
        elif own:
            name = raw
            problems.append("its name cannot be read")
        if problems:
            where = "kept from melo_sound" if own else f"in an object of {crate} that names melo_sound"
            violations.append(f"{size} bytes of {kind.replace('_', ' ')} {where}: {name}: {'; '.join(sorted(set(problems)))}")
    return violations


def map_output_sections(text: str) -> dict[str, tuple[int, int]]:
    """Each output section of a linker map: its address and its size."""
    found = {}
    for line in text.splitlines():
        entry = _MAP_LINE.match(line)
        if entry and len(entry.group(5)) == 0:
            found[entry.group(6).strip()] = (int(entry.group(1), 16), int(entry.group(3), 16))
    return found


def map_symbol_addresses(text: str) -> dict[str, set[int]]:
    """Each symbol of a linker map with the addresses it is at."""
    found: dict[str, set[int]] = defaultdict(set)
    for line in text.splitlines():
        entry = _MAP_LINE.match(line)
        if entry and len(entry.group(5)) >= 16:
            found[entry.group(6).strip()].add(int(entry.group(1), 16))
    return found


def layout_mismatch(map_text: str, sections, dynamic_symbols) -> str | None:
    """Why `map_text` is not the map of the library with these loaded `sections` (name, address, size) and
    these exported `dynamic_symbols` (name, address); None when it is.

    A link with any other code or data lays the library out otherwise, so a map that agrees on every loaded
    section and on every exported symbol describes this library. With nothing to compare there is no match.
    """
    mapped = map_output_sections(map_text)
    if not mapped:
        return "the map holds no output section"
    if not sections:
        return "the library states no loaded section"
    if not dynamic_symbols:
        return "the library exports no symbol to compare"
    for name, address, size in sections:
        if name not in mapped:
            return f"the map holds no section {name}"
        if mapped[name] != (address, size):
            return f"section {name} is at {address:#x} with {size:#x} bytes in the library and at {mapped[name][0]:#x} with {mapped[name][1]:#x} in the map"
    symbols = map_symbol_addresses(map_text)
    for name, address in dynamic_symbols:
        # A Thumb function's address carries its lowest bit in the symbol table.
        if name not in symbols:
            return f"the map holds no symbol {name}"
        if (address & ~1) not in {at & ~1 for at in symbols[name]}:
            return f"symbol {name} is at {address:#x} in the library and elsewhere in the map"
    return None


def llvm_tool(name: str) -> Path:
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    properties = JAMMER / "local.properties"
    if not sdk and properties.is_file():
        for line in properties.read_text().splitlines():
            if line.startswith("sdk.dir="):
                sdk = line.split("=", 1)[1].strip()
    if not sdk:
        raise SystemExit("the Android SDK was not found: set ANDROID_HOME or sdk.dir in the app's local.properties")
    ndks = sorted(path for path in (Path(sdk) / "ndk").iterdir() if path.is_dir())
    if not ndks:
        raise SystemExit(f"no NDK (Native Development Kit) under {sdk}/ndk")
    tools = sorted((ndks[-1] / "toolchains" / "llvm" / "prebuilt").glob(f"*/bin/{name}"))
    if not tools:
        raise SystemExit(f"{name} was not found in {ndks[-1]}")
    return tools[0]


def ndk_home() -> Path:
    return llvm_tool("llvm-nm").parents[5]


def run_tool(name: str, *arguments) -> str:
    """The output of one of the NDK's LLVM tools. A tool that fails stops the check: its silence is no finding."""
    tool = llvm_tool(name)
    listing = subprocess.run([str(tool), *map(str, arguments)], capture_output=True, text=True, check=False)
    if listing.returncode != 0:
        raise SystemExit(f"{name} failed on {arguments[-1]} (exit status {listing.returncode}): {listing.stderr.strip()}")
    return listing.stdout


def library_symbols(library: Path) -> list[str]:
    """Every symbol of the library's symbol table and of its dynamic symbol table, demangled."""
    names = set()
    for arguments in (["--demangle"], ["--demangle", "-D"]):
        for line in run_tool("llvm-nm", *arguments, library).splitlines():
            fields = line.split(None, 2)
            if len(fields) == 3 and len(fields[1]) == 1:
                names.add(fields[2])
            elif len(fields) == 2 and len(fields[0]) == 1:
                names.add(fields[1])
    return sorted(names)


def check_library(library: Path) -> list[str]:
    """The sound-production symbols of a library. A library with no symbol at all cannot be read, and fails."""
    symbols = library_symbols(library)
    if not symbols:
        raise SystemExit(f"{library} has no symbol to read (was it stripped?); nothing can be said of it")
    return [symbol for symbol in symbols if forbidden(symbol)]


_ELF_SECTION = re.compile(r"^\s*\[\s*\d+\]\s+(\S+)\s+\S+\s+([0-9a-f]+)\s+[0-9a-f]+\s+([0-9a-f]+)\s+[0-9a-f]+\s+([A-Za-z]*)\s*\d+\s+\d+\s+\d+\s*$")


def library_layout(library: Path):
    """The library's loaded sections (name, address, size) and the symbols it exports (name, address)."""
    sections = []
    for line in run_tool("llvm-readelf", "-S", "-W", library).splitlines():
        found = _ELF_SECTION.match(line)
        if found and "A" in found.group(4):
            sections.append((found.group(1), int(found.group(2), 16), int(found.group(3), 16)))
    dynamic = []
    for line in run_tool("llvm-nm", "-D", "--defined-only", library).splitlines():
        fields = line.split(None, 2)
        if len(fields) == 3 and len(fields[1]) == 1:
            dynamic.append((fields[2], int(fields[0], 16)))
    return sections, dynamic


def map_mismatch(map_file: Path, library: Path) -> str | None:
    """Why the file `map_file` is not the linker map of `library`; None when it is."""
    if not map_file.is_file():
        return f"there is no map at {map_file}"
    sections, dynamic = library_layout(library)
    return layout_mismatch(map_file.read_text(errors="replace"), sections, dynamic)


def write_table(table, path: Path) -> None:
    kinds = ("code", "constant_data", "data", "exception_tables", "unwind_tables", "other")
    focus = ["melo_sound", "dt_synth", "dt_sound", "dt_tuning", "melo_api", "melo_uniffi", "melo_realtime_session", "melo_realtime_export", "melo_midi"]
    rest = sorted((crate for crate in table if crate not in focus), key=lambda crate: -sum(table[crate].values()))
    lines = ["crate (by the object file the bytes came from)\t" + "\t".join(kinds)]
    for crate in focus + rest:
        lines.append(crate + "\t" + "\t".join(str(table[crate][kind]) if crate in table else "0" for kind in kinds))
    lines.append("TOTAL\t" + "\t".join(str(sum(row[kind] for row in table.values())) for kind in kinds))
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n")


def report(label: str, map_file: Path | None, library: Path | None, table_path: Path | None) -> bool:
    """Checks a map and the library it was written with, prints what was found, and returns whether the
    library holds no sound production. Both are needed: with either missing there is nothing to pass."""
    if map_file is None or library is None:
        raise SystemExit(f"{label}: a check needs both the linker map and the library; nothing was checked")
    mismatch = map_mismatch(map_file, library)
    if mismatch is not None:
        print(f"{label}: FAIL: {map_file} is not the linker map of {library}: {mismatch}", file=sys.stderr)
        return False
    text = map_file.read_text(errors="replace")
    violations, remnants, table = check_map(text)
    kept = kept_melo_sound_violations(text)
    if table_path is not None:
        write_table(table, table_path)
    sound = {crate: {kind: size for kind, size in table[crate].items() if size} for crate in ("melo_sound", "dt_synth", "dt_sound") if crate in table}
    print(f"{label}: bytes by crate of origin (melo_sound, dt_synth, dt_sound): {sound}")
    symbols = check_library(library)
    if not violations and not symbols and not kept:
        if remnants:
            print(f"{label}: {len(remnants)} exception or unwind tables of sound-production functions the linker dropped remain (tables alone: no code, no symbol)")
        print(f"{label}: the map is this library's (every loaded section and every exported symbol at the same address)")
        print(f"{label}: PASS: no sound-production code, data or symbol; what is kept of melo-sound is in the list of file reading and facts")
        return True
    print(f"{label}: FAIL: the library holds sound production", file=sys.stderr)
    for line in violations:
        print(f"  map: {line}", file=sys.stderr)
    for symbol in symbols:
        print(f"  symbol: {symbol}", file=sys.stderr)
    for line in kept:
        print(f"  kept from melo-sound and not in the list: {line}", file=sys.stderr)
    return False


def target_dir() -> Path:
    """Cargo's target directory for the workspace."""
    return Path(os.environ["CARGO_TARGET_DIR"]) if os.environ.get("CARGO_TARGET_DIR") else WORKSPACE / "target"


def map_path(abi: str, features: str | None) -> Path:
    """Where the engine library's linker map is kept for `abi` and this variant: beside cargo's own output,
    which nothing here deletes and no `clean` of the app's build reaches."""
    variant = re.sub(r"[^A-Za-z0-9]+", "-", features).strip("-") if features else "release"
    return target_dir() / TRIPLES[abi] / "release" / f"melopresto_jammer_engine.{variant}.map"


def cargo_libraries(abi: str) -> list[Path]:
    """Cargo's own copies of the engine library for `abi`; with them gone, cargo links again."""
    folder = target_dir() / TRIPLES[abi] / "release"
    return [folder / ENGINE_LIBRARY, folder / "deps" / ENGINE_LIBRARY]


def cargo_command(abi: str, jni_libs: Path, features: str | None) -> list[str]:
    """The cargo command that builds the engine library for `abi`: `rustc --lib` in place of `build`, so
    that the map option reaches the engine library's own link alone."""
    command = ["cargo", "ndk", "-t", abi, "-o", str(jni_libs.resolve()), "rustc", "--release", "-p", "melopresto-jammer-engine", "--offline", "--lib"]
    if features:
        command += ["--features", features]
    return command


def build(abi: str, jni_libs: Path, features: str | None, command: list[str] | None = None) -> tuple[Path, Path]:
    """Builds the engine library for `abi` with a linker map and returns the library and its map.

    `command` is the cargo command when the caller states it (the app's Gradle build does); the map
    option is added here. The map is never deleted. When cargo had nothing to link, the map of the last
    link is still beside its output; if the map found does not match the library (another variant was
    linked since, or the map is gone), cargo's own copies of the library are removed and cargo is run
    once more, which links and writes both anew.
    """
    jni_libs.mkdir(parents=True, exist_ok=True)
    map_file = map_path(abi, features)
    map_file.parent.mkdir(parents=True, exist_ok=True)
    library = jni_libs / abi / ENGINE_LIBRARY
    command = list(command) if command else cargo_command(abi, jni_libs, features)
    if "melopresto-jammer-engine" not in command or "rustc" not in command:
        raise SystemExit(f"the cargo command does not build the engine library with rustc: {' '.join(command)}")
    command += ["--", "-C", f"link-arg=-Wl,-Map={map_file}"]
    environment = dict(os.environ, ANDROID_NDK_HOME=os.environ.get("ANDROID_NDK_HOME") or str(ndk_home()))
    for attempt in (1, 2):
        # The library packaged is the one this run of cargo hands over, never one left from before.
        library.unlink(missing_ok=True)
        subprocess.run(command, cwd=WORKSPACE, env=environment, check=True)
        if not library.is_file():
            raise SystemExit(f"the build for {abi} left no {library}")
        mismatch = map_mismatch(map_file, library)
        if mismatch is None:
            break
        if attempt == 2:
            library.unlink(missing_ok=True)
            raise SystemExit(f"the engine library for {abi} was linked again and still has no linker map that matches it: {mismatch}")
        print(f"{ENGINE_LIBRARY} {abi}: {mismatch}; linking the library again so that its map is written with it", flush=True)
        for copy in cargo_libraries(abi):
            copy.unlink(missing_ok=True)
    # cargo-ndk also copies the melo-uniffi dependency's own shared library; the app ships one
    # library, the engine's, which already holds that binding.
    (jni_libs / abi / "libmelo_uniffi.so").unlink(missing_ok=True)
    return library, map_file


def command_build(arguments) -> int:
    passed = True
    abis = arguments.abi or ABIS
    if arguments.cargo and len(abis) != 1:
        raise SystemExit("a stated cargo command builds one ABI: give --abi once")
    for abi in abis:
        library, map_file = build(abi, arguments.jni_libs, arguments.features, arguments.cargo)
        table = arguments.tables / f"{abi}.by_crate.tsv" if arguments.tables else None
        label = f"{ENGINE_LIBRARY} {abi}" + (f" ({arguments.features})" if arguments.features else " (release)")
        if not report(label, map_file, library, table):
            # Nothing may be packaged from a library that failed.
            library.unlink(missing_ok=True)
            passed = False
        elif arguments.maps:
            # A copy for readers; the map the check read stays beside cargo's output.
            arguments.maps.mkdir(parents=True, exist_ok=True)
            (arguments.maps / f"{abi}.map").write_bytes(map_file.read_bytes())
    return 0 if passed else 1


def command_check(arguments) -> int:
    return 0 if report(arguments.label, arguments.map, arguments.lib, arguments.table) else 1


def package_libraries(names) -> list[tuple[str, str]]:
    """The native libraries among a package's entries, each with its ABI: `lib/<abi>/…` in an APK,
    `<module>/lib/<abi>/…` in an app bundle."""
    found = []
    for name in sorted(names):
        entry = re.fullmatch(r"(?:[^/]+/)?lib/([^/]+)/[^/]+\.so", name)
        if entry:
            found.append((entry.group(1), name))
    return found


def command_apk(arguments) -> int:
    """Of the package's native libraries, only MeloPresto Synth's plug-in library holds sound production."""
    passed = True
    scratch = arguments.scratch
    scratch.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(arguments.apk) as package:
        libraries = package_libraries(package.namelist())
        if not libraries:
            print(f"FAIL: {arguments.apk} holds no native library", file=sys.stderr)
            return 1
        for _abi, name in libraries:
            extracted = scratch / name.replace("/", "__")
            extracted.write_bytes(package.read(name))
            is_synth = Path(name).name == SYNTH_LIBRARY
            is_engine = Path(name).name == ENGINE_LIBRARY
            # Third-party libraries may be stripped to their exported symbols; the two libraries of
            # MeloPresto's own must have symbols to read.
            symbols = [symbol for symbol in library_symbols(extracted) if forbidden(symbol)] if not (is_synth or is_engine) else check_library(extracted)
            holds = f"{len(symbols)} sound-production symbols" if symbols else "no sound-production symbol"
            print(f"{name}\t{extracted.stat().st_size} bytes\t{holds}")
            if symbols and not is_synth:
                passed = False
                print(f"FAIL: {name} holds sound production: {', '.join(symbols[:8])}{' …' if len(symbols) > 8 else ''}", file=sys.stderr)
            if is_synth and not symbols:
                passed = False
                print(f"FAIL: {name} is MeloPresto Synth's library and holds no sound production; the check reads nothing", file=sys.stderr)
            extracted.unlink()
        names = {name for _abi, name in libraries}
        for abi in sorted({abi for abi, _name in libraries}):
            for needed in (ENGINE_LIBRARY, SYNTH_LIBRARY):
                if not any(name.endswith(f"lib/{abi}/{needed}") for name in names):
                    passed = False
                    print(f"FAIL: no lib/{abi}/{needed}", file=sys.stderr)
    print(("PASS" if passed else "FAIL") + f": {arguments.apk.name}: only {SYNTH_LIBRARY} may hold sound production")
    return 0 if passed else 1


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command")
    build_parser = commands.add_parser("build", help="build the engine library with a linker map for each ABI and check each")
    build_parser.add_argument("--jni-libs", type=Path, default=WORKSPACE / "target" / "jammer-no-sound-production" / "jniLibs")
    build_parser.add_argument("--maps", type=Path, help="copy each checked map here, for readers")
    build_parser.add_argument("--tables", type=Path, help="write each ABI's bytes by crate here")
    build_parser.add_argument("--features", help="Cargo features of the engine crate (the debug variant's jammer-debug-param-bridge)")
    build_parser.add_argument("--abi", action="append", choices=ABIS)
    build_parser.add_argument("cargo", nargs=argparse.REMAINDER, help="after `--`: the cargo command for one ABI, as the app's build states it")
    build_parser.set_defaults(run=command_build)
    check_parser = commands.add_parser("check", help="check one linker map and the library it was written with")
    check_parser.add_argument("--map", type=Path)
    check_parser.add_argument("--lib", type=Path)
    check_parser.add_argument("--table", type=Path)
    check_parser.add_argument("--label", default="library")
    check_parser.set_defaults(run=command_check)
    apk_parser = commands.add_parser("apk", help="check which native libraries of a built APK or app bundle hold sound production")
    apk_parser.add_argument("apk", type=Path)
    apk_parser.add_argument("--scratch", type=Path, default=WORKSPACE / "target" / "jammer-no-sound-production" / "apk")
    apk_parser.set_defaults(run=command_apk)
    arguments = parser.parse_args(argv if argv is not None else (sys.argv[1:] or ["build"]))
    if getattr(arguments, "cargo", None):
        arguments.cargo = [word for word in arguments.cargo if word != "--"] if arguments.cargo[0] == "--" else arguments.cargo
    if not getattr(arguments, "run", None):
        parser.error("a command is needed: build, check or apk")
    return arguments.run(arguments)


if __name__ == "__main__":
    sys.exit(main())

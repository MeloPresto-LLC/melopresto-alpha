#!/usr/bin/env python3
"""Regenerate the browser library bundle from the canonical MeloPresto Sound library.

  Sounds/library/{temperaments,bodies,sounds}/*  --->  sdk/web/melo-sound/melo_library.js
                                                  --->  sdk/web/melo-sound/melo_sound_library_text.js

`melo_sound_library_text.js` sets `globalThis.MELO_SOUND_LIBRARY_JSON` to the library
text that `melo-wasm` takes: one JSON string holding the verbatim text of every
temperament, body and sound file, each kind in file-name order. The browser pages hand
it to `new WasmModalEngine(text)` and to the `melo_sound_*` catalog exports.

`melo_library.js` is browser fallback/comparison data. The browser path
for sound is `melo-wasm` -> `melo-api` -> `melo-sound`, and `build_prototype.py`
overlays the catalog with WASM/API-backed data when the prototype starts.

The fallback bundle carries two views over the same source files:

- `catalog`: Apache/API-facing preset metadata plus canonical MeloPresto Sound JSON,
  keyed by file name for UI/import/export workflows.
- `instruments`: the flattened playback table consumed only by the secondary
  JS modal engine fallback.

Re-run this whenever you change the library; then run build_prototype.py.
"""
import os, glob, json

HERE = os.path.dirname(os.path.abspath(__file__))            # .../sdk/web/melo-sound
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))  # repo root (sdk/web/melo-sound -> 3 up)
LIB  = os.path.join(ROOT, "Sounds", "library")
WEBLIB = os.path.join(HERE, "melo_library.js")
TEXTLIB = os.path.join(HERE, "melo_sound_library_text.js")
GENERATED_HEADER = """// GENERATED SDK DEMO SUPPORT FILE.
// Source: Sounds/library/{temperaments,bodies,sounds}.
// Rebuild: python3 sdk/web/melo-sound/build_library.py && python3 sdk/web/melo-sound/build_prototype.py
// Do not hand-edit this generated file; edit the sources or generator.
"""

def scalar(v):
    """2032 stored some params as [value, ramp]; take the leading scalar."""
    while isinstance(v, list):
        v = v[0] if v else None
    return v

def required_tuning(tuning, key, file_name):
    """A tuning value the sound must state; the builder writes none of its own."""
    value = scalar(tuning.get(key))
    if value is None:
        raise SystemExit(f"{file_name}: the sound states no tuning.{key}")
    return value

# ---- gather the canonical library -----------------------------------------
def norm_temp(s):
    """Normalize a temperament name for lookup (lowercase, drop -/_), matching the Rust engine."""
    return "".join(c for c in str(s).lower() if c not in "-_")

# Embed EVERY temperament in the library (not just syntonic) so each preset can be rendered
# with its own partial map. Keyed by normalized name (so `dbl-meantone` matches `dbl_meantone`).
temperaments = {}
for p in glob.glob(os.path.join(LIB, "temperaments", "*.temperament.json")):
    td = json.load(open(p))
    key = norm_temp(os.path.basename(p)[: -len(".temperament.json")])
    entry = {
        "period": td["period_cents"]["default"],
        "generator": td["generator"]["cents"]["default"],
        "nPer": td["partials"]["n_period"],
        "nGen": td["partials"]["n_generator"],
    }
    temperaments[key] = entry
bodies = {}
for p in glob.glob(os.path.join(LIB, "bodies", "*.body.json")):
    b = json.load(open(p))
    bodies[b["name"]] = [[round(x, 5) for x in m] for m in b["modes"]]

inst_path = {}
instruments = []
catalog_entries = []
presets_by_file = {}
for p in sorted(glob.glob(os.path.join(LIB, "sounds", "*.melosound"))):
    s = json.load(open(p)); t = s["tuning"]; name = s["meta"]["name"]
    file_name = os.path.basename(p)
    td = t.get("tone_diamond") or {}
    inst_path[name] = p
    meta = s.get("meta") or {}
    catalog_entries.append({
        "name": name,
        "file_name": file_name,
        "source": meta.get("source"),
        "authors": meta.get("authors") or [],
        "rights": meta.get("rights"),
        "temperament": t.get("temperament"),
        "body_model": (s.get("body") or {}).get("model"),
    })
    presets_by_file[file_name] = s
    exc = s.get("exciter") or {}
    res = s.get("resonator") or {}
    pluck = exc.get("pluck") or {}
    cont = exc.get("continuous") or {}
    bow = exc.get("bow") or {}
    noise = exc.get("noise") or {}
    def adsr(d):  # [attack_ms, decay_ms, sustain, release_ms] for a 2032 adsr~
        return [scalar(d.get("attack")), scalar(d.get("decay")),
                scalar(d.get("sustain")), scalar(d.get("release"))]
    instruments.append({
        "name": name,
        "body": s["body"]["model"],
        "exciter_type": int(scalar(exc.get("type_id")) or 0),
        # tuning / spectrum (DTSpectrum)
        "temperament": t.get("temperament"),                      # per-preset temperament name
        "tone_diamond": {                                         # Tone Diamond X/Y control point
            "x": scalar(td.get("x")) or 0,
            "y": scalar(td.get("y")) or 0,
        },
        "generator_cents": required_tuning(t, "generator_cents", file_name),
        "period_cents": required_tuning(t, "period_cents", file_name),
        "reference_tone": required_tuning(t, "reference_tone", file_name),
        "prime_limit": scalar(t.get("prime_limit")),              # PrimeLimit 0/1/2 -> 5/7/11-limit
        # plucked-string voicing (2032 `p StringGains`)
        "pluck_position": scalar(pluck.get("position")),
        "pluck_size": scalar(pluck.get("size")),
        "brightness": scalar(res.get("brightness")),
        # per-partial decay model (2032: rate=(f*0.0034)^(Material/100)*ln(1000)/(Decay/10))
        "material": scalar(res.get("material")),
        "decay": scalar(res.get("decay")),
        "note_off_decay": scalar(res.get("note_off_decay")),
        # exciter — impact (p Imp) and bow/noise (p Bow)
        "impact_hardness": scalar((exc.get("impact") or {}).get("hardness")),
        "cont_fade": scalar(cont.get("fade")),
        "noise_cf": scalar(cont.get("pitch")),
        "noise_q": scalar(cont.get("q")),
        "bow_adsr": adsr(bow),
        "noise_adsr": adsr(noise),
        # body crossfade (p Body BodyXFade) and reverb (freeverb~)
        "body_xfade": scalar((s.get("body") or {}).get("xfade")),
        "rev_mix": scalar(((s.get("fx") or {}).get("reverb") or {}).get("mix")),
        "rev_damp": scalar(((s.get("fx") or {}).get("reverb") or {}).get("damping")),
        "rev_room": scalar(((s.get("fx") or {}).get("reverb") or {}).get("room_size")),
        # vibrato (p Vibrato): pitch *= 1 + amount*fadeIn*sin(2*pi*speed*t)
        "vib_amount": scalar(((s.get("fx") or {}).get("vibrato") or {}).get("amount")),
        "vib_attack": scalar(((s.get("fx") or {}).get("vibrato") or {}).get("attack")),
        "vib_speed": scalar(((s.get("fx") or {}).get("vibrato") or {}).get("speed")),
        # 2032's master Volume (applied as the freeverb dry/wet level)
        "volume": scalar((s.get("global") or {}).get("volume")) or 0.5,
    })

lib = {
    "catalog": {
        "entries": sorted(catalog_entries, key=lambda e: e["name"]),
        "presets_by_file": presets_by_file,
    },
    "temperaments": temperaments,
    "bodies": bodies,
    "instruments": instruments,
}

def write_web():
    open(WEBLIB, "w").write(
        GENERATED_HEADER
        + "globalThis.MELO_LIBRARY = "
        + json.dumps(lib, separators=(",", ":"))
        + ";\n"
    )

# Per-instrument loudness now comes straight from 2032's Volume (set as "gain" above).
# The old measured "makeup gain" that flattened every instrument to one level is gone.
write_web()

def library_text():
    """The text of every library file, verbatim, as the JSON text `melo-wasm` takes."""
    def read(path):
        with open(path, encoding="utf-8", newline="") as f:
            return f.read()
    def files(kind):
        return sorted(glob.glob(os.path.join(LIB, kind, "*")))
    return json.dumps({
        "temperaments": [read(p) for p in files("temperaments")],
        "bodies": [read(p) for p in files("bodies")],
        "sounds": [{"file_name": os.path.basename(p), "text": read(p)} for p in files("sounds")],
    }, separators=(",", ":"))

def write_text_library():
    literal = json.dumps(library_text()).replace("<", "\\u003c")
    with open(TEXTLIB, "w") as f:
        f.write(GENERATED_HEADER + "globalThis.MELO_SOUND_LIBRARY_JSON = " + literal + ";\n")


# Clean up: drop the obsolete makeup `gain` field from the canonical files
# (their loudness lives in global.volume, the source of truth).
cleaned = 0
for p in inst_path.values():
    d = json.load(open(p))
    if "gain" in d:
        del d["gain"]; json.dump(d, open(p, "w"), indent=1); cleaned += 1

write_text_library()

gs = [it["volume"] for it in lib["instruments"]]
print(f"regenerated {os.path.relpath(WEBLIB, ROOT)} — master Volume range ({round(min(gs),2)}..{round(max(gs),2)})")
print(f"regenerated {os.path.relpath(TEXTLIB, ROOT)}")
print(f"removed obsolete makeup-gain field from {cleaned} canonical files")

/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * melo_synth_abi.h — the typed C ABI (version 1) over the MeloPresto Rust engine
 * for audio plug-in shells (first host: the MeloPresto Synth VST3 instrument, bundle MeloPresto Synth.vst3).
 *
 * This header is the ONE authoritative declaration of the boundary
 * (GEN-001); `melo-synth-bridge/src/melo_synth/ffi.rs` implements it and a
 * Rust test checks the constants below against the Rust side, and the C++
 * shell checks struct sizes/offsets with static_assert.
 *
 * Design (Code_Architecture_Rules ARCH-001, ARCH-005, API-006, DEP-006,
 * RT-001, RT-003):
 *  - Rust is the only sonic/tuning authority. The shell marshals host events
 *    into the typed structs below; it never computes pitch, tuning, lattice,
 *    timbre or body facts.
 *  - Opaque handle. create/destroy/prepare/state and instrument listing are
 *    NOT real-time safe and must run off the audio thread. process, the
 *    per-block queries and the parameter metadata/mapping calls are
 *    real-time safe: no allocation, no blocking, no I/O, no logging.
 *  - No JSON, no unwinding and no Rust-owned memory crosses the boundary in
 *    the real-time calls: every argument is a scalar or a caller-owned plain
 *    buffer, every result is a status code or a plain struct.
 *  - Threading: exactly one thread at a time may call the audio-side
 *    functions (process and the audio-side queries) on a handle; the
 *    off-thread functions may run concurrently with process — they hand work
 *    to the audio thread through lock-free slots inside the Rust adapter.
 */

#ifndef MELO_SYNTH_ABI_H
#define MELO_SYNTH_ABI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- version ---------------------------------------------------------- */

#define MELO_SYNTH_ABI_VERSION 1u

/* ---- status codes ------------------------------------------------------ */

typedef enum MeloSynthStatus {
    MELO_SYNTH_OK = 0,
    MELO_SYNTH_E_NULL = 1,              /* a required pointer was NULL */
    MELO_SYNTH_E_INVALID_ARG = 2,       /* a scalar argument was out of range / non-finite */
    MELO_SYNTH_E_NOT_PREPARED = 3,      /* process before prepare */
    MELO_SYNTH_E_DUPLICATE_VOICE = 4,   /* note id already active */
    MELO_SYNTH_E_VOICE_NOT_FOUND = 5,   /* note id not active */
    MELO_SYNTH_E_LATTICE_OUT_OF_SCOPE = 6,
    MELO_SYNTH_E_NO_INSTRUMENT = 7,
    MELO_SYNTH_E_STATE_INVALID = 8,     /* malformed / truncated / unknown-version state: prior state kept */
    MELO_SYNTH_E_BUFFER_TOO_SMALL = 9,
    MELO_SYNTH_E_UNSUPPORTED_PARAM = 10,
    MELO_SYNTH_E_INTERNAL = 11
} MeloSynthStatus;

/* ---- frozen identifiers ------------------------------------------------ */

/* Host parameters (frozen, owner decision 2026-08-19). */
#define MELO_SYNTH_PARAM_OUTPUT_VOLUME   0x4A530001u
#define MELO_SYNTH_PARAM_AROUSAL         0x4A530010u
#define MELO_SYNTH_PARAM_BLUE_AXIS       0x4A530011u
#define MELO_SYNTH_PARAM_GENERATOR_CENTS 0x4A530020u
#define MELO_SYNTH_PARAM_PERIOD_CENTS    0x4A530021u
#define MELO_SYNTH_PARAM_TONE_DIAMOND_X  0x4A530022u
#define MELO_SYNTH_PARAM_TONE_DIAMOND_Y  0x4A530023u
#define MELO_SYNTH_PARAM_INSTRUMENT      0x4A530030u
#define MELO_SYNTH_PARAM_COUNT           8u

/* Custom VST3 Note Expression types carrying MeloPresto lattice identity.
 * Owner-migrated 2026-08-21 into Steinberg's kCustomStart..kCustomEnd range. */
#define MELO_SYNTH_NOTE_EXPRESSION_NPER  100000u   /* "melo.note.nPer" */
#define MELO_SYNTH_NOTE_EXPRESSION_NGEN  100001u   /* "melo.note.nGen" */

/* VST3 kTuningTypeID value mapping (pluginterfaces/vst/ivstnoteexpression.h):
 * plain semitones = 240 * (norm - 0.5); cents = 24000 * (norm - 0.5). */
#define MELO_SYNTH_VST3_TUNING_CENTS_PER_UNIT 24000.0

/* ---- events (real-time) ------------------------------------------------ */

typedef enum MeloSynthEventKind {
    MELO_SYNTH_EVENT_NOTE_ON = 1,        /* note_id, pitch, channel, velocity, tuning_cents */
    MELO_SYNTH_EVENT_NOTE_OFF = 2,       /* note_id (or legacy pitch/channel when note_id < 0) */
    MELO_SYNTH_EVENT_NOTE_TUNING = 3,    /* note_id, value = VST3 kTuningTypeID normalized [0,1] */
    MELO_SYNTH_EVENT_NOTE_NPER = 4,      /* note_id, value = discrete-step normalized nPer */
    MELO_SYNTH_EVENT_NOTE_NGEN = 5,      /* note_id, value = discrete-step normalized nGen */
    MELO_SYNTH_EVENT_PARAM = 6,          /* param_id, value = normalized [0,1] */
    MELO_SYNTH_EVENT_ALL_NOTES_OFF = 7,  /* release every voice (tails ring) */
    MELO_SYNTH_EVENT_RESET = 8           /* drop every voice immediately (panic) */
} MeloSynthEventKind;

/* One sample-positioned event. 40 bytes, 8-byte aligned (asserted on both
 * sides). Events may arrive in any order; the engine applies them in
 * (sample_offset, kind order: off/reset, param, note on, lattice, tuning,
 * arrival order) and renders between offsets. */
typedef struct MeloSynthEvent {
    uint32_t kind;          /* MeloSynthEventKind */
    uint32_t sample_offset; /* 0 <= offset < frames (clamped to frames-1) */
    int32_t  note_id;       /* VST3 note identifier >= 0; < 0 = legacy pitch/channel identity */
    int32_t  pitch;         /* NOTE_ON/OFF: VST3 pitch 0..127 (transport key of the exact pitch) */
    int32_t  channel;       /* NOTE_ON/OFF: bus channel (legacy identity only) */
    uint32_t param_id;      /* PARAM: one of the MELO_SYNTH_PARAM_* ids */
    float    velocity;      /* NOTE_ON/OFF: [0,1] */
    float    tuning_cents;  /* NOTE_ON: VST3 NoteOnEvent.tuning, full residual cents */
    double   value;         /* PARAM / NOTE_TUNING / NOTE_NPER / NOTE_NGEN: normalized value */
} MeloSynthEvent;

#define MELO_SYNTH_MAX_EVENTS_PER_CHUNK 4096u  /* larger lists are processed in chunks */

/* Per-block diagnostics (all plain counters; optional out-parameter). */
typedef struct MeloSynthProcessInfo {
    uint32_t active_voices;     /* core voices sounding (held + releasing) after the block */
    uint32_t host_voices;       /* host-identified voices reserved after the block */
    uint32_t rejected_events;   /* events refused (duplicate id, unknown id, bad value, ...) */
    uint32_t chunked_events;    /* events beyond MELO_SYNTH_MAX_EVENTS_PER_CHUNK applied late (same block) */
    uint32_t pending_applied;   /* 1 if a pending state/instrument was adopted at block start */
    uint32_t silent;            /* 1 if no voice sounds and the block was digital silence */
    float    peak;              /* max |sample| over both channels */
} MeloSynthProcessInfo;

/* ---- parameter registry (one source; real-time safe, pure) ---------------- */

#define MELO_SYNTH_PARAM_FLAG_AUTOMATABLE 1u
#define MELO_SYNTH_PARAM_FLAG_LIST        2u   /* discrete list (instrument selection) */

typedef struct MeloSynthParamInfo {
    uint32_t id;
    uint32_t flags;
    int32_t  step_count;          /* 0 = continuous; N = N+1 discrete values */
    uint32_t state_version;       /* state envelope version that introduced the parameter */
    double   min_plain;
    double   max_plain;
    double   default_plain;
    double   default_normalized;
    char     title[64];           /* UTF-8, NUL-terminated */
    char     short_title[16];
    char     units[16];
} MeloSynthParamInfo;

/* ---- lifecycle (NOT real-time safe) ------------------------------------ */

typedef struct MeloSynth MeloSynth;   /* opaque */

uint32_t melo_synth_abi_version(void);

/* Create an engine over the MeloPresto Sound library the caller hands in:
 * `library_json` points at `library_len` bytes of UTF-8 text in the form
 * {"temperaments": [file text, ...], "bodies": [file text, ...],
 *  "sounds": [{"file_name": name, "text": file text}, ...]}
 * (the MeloPresto Synth bundle carries it as
 * Contents/Resources/melo_sound_library.json). No NUL terminator is needed;
 * the text is read during the call and not kept. NULL on failure, including
 * a NULL pointer, text that is not UTF-8, or text the engine cannot read. */
MeloSynth* melo_synth_create(const char* library_json, size_t library_len);
void melo_synth_destroy(MeloSynth* synth);

/* Prepare for processing at `sample_rate` with blocks of at most
 * `max_block_frames`. Allocates; resets all voices. Call again on any
 * sample-rate / block-size change (off the audio thread). */
MeloSynthStatus melo_synth_prepare(MeloSynth* synth, double sample_rate, uint32_t max_block_frames);

/* Hard reset: drop every voice immediately (deactivation / panic). Real-time
 * safe, but call it only when no process call is running (hosts sequence
 * setActive(false) with processing). */
MeloSynthStatus melo_synth_reset(MeloSynth* synth);

/* Instrument list (NOT real-time safe: copies a UTF-8 name into buf). */
uint32_t melo_synth_instrument_count(const MeloSynth* synth);
MeloSynthStatus melo_synth_instrument_name(const MeloSynth* synth, uint32_t index, char* buf, size_t cap);

/* ---- lattice note-expression transport (pure; real-time safe) ------------- */

/* The Kernel-declared coordinate bounds the plug-in advertises for its two
 * custom note-expression types (discrete-step encoding: stepCount = max - min,
 * normalized = (coord - min) / stepCount, default = encoding of 0). A host
 * reads them from the plug-in's NoteExpressionTypeInfo; nothing else needs a
 * copy. Any out-pointer may be NULL. */
void melo_synth_lattice_bounds(int32_t* nper_min, int32_t* nper_max, int32_t* ngen_min, int32_t* ngen_max);

/* ---- parameters (real-time safe unless noted) --------------------------- */

uint32_t melo_synth_param_count(void);
MeloSynthStatus melo_synth_param_info(const MeloSynth* synth, uint32_t index, MeloSynthParamInfo* out);
/* Mapping between the host's normalized [0,1] and the declared plain unit. */
double melo_synth_param_normalized_to_plain(const MeloSynth* synth, uint32_t id, double normalized);
double melo_synth_param_plain_to_normalized(const MeloSynth* synth, uint32_t id, double plain);
/* Current value (the last value applied or requested), normalized. */
double melo_synth_param_get_normalized(const MeloSynth* synth, uint32_t id);
/* Display string for a value (NOT real-time safe: copies into buf). */
MeloSynthStatus melo_synth_param_value_string(const MeloSynth* synth, uint32_t id, double normalized, char* buf, size_t cap);

/* ---- processing (real-time) -------------------------------------------- */

/* Apply `count` events positioned within [0, frames) and render `frames`
 * stereo samples into left/right (caller-owned, at least `frames` each;
 * overwritten, not accumulated). `info` may be NULL. */
MeloSynthStatus melo_synth_process(MeloSynth* synth,
                                   const MeloSynthEvent* events, uint32_t count,
                                   float* left, float* right, uint32_t frames,
                                   MeloSynthProcessInfo* info);

/* Audio-side queries (real-time safe). */
uint32_t melo_synth_host_voice_count(const MeloSynth* synth);
uint32_t melo_synth_active_voice_count(const MeloSynth* synth);
/* Whether a host voice exists; fills sounding Hz / lattice when it does. */
MeloSynthStatus melo_synth_host_voice(const MeloSynth* synth, int32_t note_id,
                                      float* base_hz, float* sounding_hz,
                                      int32_t* has_lattice, int32_t* n_per, int32_t* n_gen,
                                      int32_t* releasing);
/* Reported latency (frames) and a bounded tail estimate (frames) at the
 * prepared sample rate. */
uint32_t melo_synth_latency_frames(const MeloSynth* synth);
uint32_t melo_synth_tail_frames(const MeloSynth* synth);

/* ---- state (NOT real-time safe; versioned transactional envelope) -------- */

/* Serialize the current state (plug-in identity, envelope version, selected
 * instrument name, the six parameters). Two-call pattern: pass NULL/0 to
 * query the size. */
MeloSynthStatus melo_synth_state_write(const MeloSynth* synth, uint8_t* buf, size_t cap, size_t* written);
/* Validate and stage a state; applied atomically at the next process (and
 * reflected immediately in the parameter readbacks). Malformed, truncated or
 * unknown-version input is rejected and the prior state stays active. */
MeloSynthStatus melo_synth_state_read(MeloSynth* synth, const uint8_t* buf, size_t len);

/* Off-thread instrument selection by index (stages a prepared switch that
 * the audio thread adopts at the next process). */
MeloSynthStatus melo_synth_request_instrument(MeloSynth* synth, uint32_t index);

#ifdef __cplusplus
}
#endif

#endif /* MELO_SYNTH_ABI_H */

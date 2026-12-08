// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#ifndef MELOPRESTO_INSTRUMENTS_IOS_H
#define MELOPRESTO_INSTRUMENTS_IOS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MeloPrestoInstrument MeloPrestoInstrument;

enum {
    MELOPRESTO_SYNTH = 1,
    MELOPRESTO_SINGER = 2,
    MELOPRESTO_INSTRUMENT_MAX_FRAMES = 8192,
    MELOPRESTO_INSTRUMENT_MAX_WORDS = 4096
};

// Call on a control thread. The UTF-8 sound library must outlive this call only.
// Returns NULL if the instrument, library, sample rate or frame limit is invalid.
MeloPrestoInstrument *melo_ios_instrument_create(
    uint32_t kind, const uint8_t *library, size_t library_length,
    double sample_rate, uint32_t max_frames);

// Control-thread preset catalog and selection, from the shared Instance.
size_t melo_ios_instrument_preset_count(const MeloPrestoInstrument *instrument);
size_t melo_ios_instrument_preset_name(const MeloPrestoInstrument *instrument, size_t index, uint8_t *buffer, size_t capacity);
bool melo_ios_instrument_select_preset(const MeloPrestoInstrument *instrument, uint32_t index);

// Request a voice and decoder reset at the start of the next render.
void melo_ios_instrument_reset(const MeloPrestoInstrument *instrument);

// Call only after rendering has stopped. Passing NULL is allowed.
void melo_ios_instrument_destroy(MeloPrestoInstrument *instrument);

// Allocation-free render. Use the host's preallocated, non-overlapping planar float buffers.
// Words are in host byte order. NULL is allowed for words when word_count is zero.
// To place Audio Unit events at exact sample offsets, split the frame range at event
// boundaries and supply each boundary's messages at the start of the next range.
// False means no valid instrument audio, and valid output buffers are silenced.
bool melo_ios_instrument_render(
    const MeloPrestoInstrument *instrument, const uint32_t *words, size_t word_count,
    float *left, float *right, uint32_t frames);

#ifdef __cplusplus
}
#endif

#endif

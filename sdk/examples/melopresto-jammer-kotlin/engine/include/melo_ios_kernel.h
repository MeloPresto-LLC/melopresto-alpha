// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#ifndef MELO_IOS_KERNEL_H
#define MELO_IOS_KERNEL_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Returned strings are owned by Rust; release them with melo_ios_string_free.
// A null pointer denotes an invalid request.
char *melo_ios_pane_layout_json(double width, double height, double px_per_mm,
                                double finger_width_mm, bool mirrored,
                                int32_t anchor_n_gen, int32_t anchor_octave);
char *melo_ios_touch_hits_json(const char *layout_json, double x, double y);

// Release a prepared pane with melo_ios_prepared_touch_hits_free.
typedef struct MeloIosPreparedHits MeloIosPreparedHits;
MeloIosPreparedHits *melo_ios_prepare_touch_hits(const char *layout_json);
// The first integer is the hit count, followed by one (n_per, n_gen) pair per
// hit in nearest-first order. Read before querying again or freeing the pane.
// Calls on a pane must be serialized. Null denotes an invalid request.
const int32_t *melo_ios_prepared_touch_hits(MeloIosPreparedHits *prepared, double x, double y);
void melo_ios_prepared_touch_hits_free(MeloIosPreparedHits *prepared);

char *melo_ios_note_name_display_label(int32_t n_per, int32_t n_gen);
bool melo_ios_is_diatonic(int32_t n_gen);
// Returns -1 when the period/generator point has no note in the available register.
int32_t melo_ios_dtf0_note_for_period_generator(int32_t n_per, int32_t n_gen);
char *melo_ios_universal_defaults_json(void);
void melo_ios_string_free(char *value);

#ifdef __cplusplus
}
#endif

#endif

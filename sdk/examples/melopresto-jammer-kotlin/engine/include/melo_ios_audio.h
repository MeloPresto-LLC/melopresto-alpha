/* SPDX-FileCopyrightText: 2026 Jim Plamondon */
/* SPDX-License-Identifier: Apache-2.0 */
#ifndef MELO_IOS_AUDIO_H
#define MELO_IOS_AUDIO_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MeloIosAudio MeloIosAudio;

/* Returns null on invalid library JSON or RemoteIO setup failure. The Rust
 * callback plays lesson clicks. Swift hosts AUv3 sound. */
MeloIosAudio *melo_ios_audio_create(const char *library_json);
/* Configure and activate AVAudioSession before starting. Zero means success. */
int32_t melo_ios_audio_start(MeloIosAudio *audio);
int32_t melo_ios_audio_stop(MeloIosAudio *audio);
void melo_ios_audio_destroy(MeloIosAudio *audio);
/* Serialize all handle calls on the app thread. Process queued inputs there
 * before draining any destination, including when no local AU is selected. */
void melo_ios_audio_process_controls(MeloIosAudio *audio);
void melo_ios_audio_note_on(MeloIosAudio *audio, uint16_t note, float velocity, uint64_t captured_ns);
void melo_ios_audio_note_off(MeloIosAudio *audio, uint16_t note, uint64_t captured_ns);
void melo_ios_audio_all_off(MeloIosAudio *audio);
void melo_ios_audio_silence_now(const MeloIosAudio *audio);
/* The same Kernel-owned Shift operations exposed to Android. A refused
 * command returns zero. Positions are lattice coordinates, never MIDI keys. */
uint8_t melo_ios_audio_shift_delta_from_do0(int32_t n_per, int32_t n_gen,
                                             int32_t *delta_n_per, int32_t *delta_n_gen);
uint8_t melo_ios_audio_transpose_reference(const MeloIosAudio *audio,
                                            int32_t delta_n_per, int32_t delta_n_gen,
                                            uint64_t captured_ns);
uint8_t melo_ios_audio_select_tuning_preset(const MeloIosAudio *audio,
                                             int32_t index, uint64_t captured_ns);
char *melo_ios_audio_note_pitch_labels_json(const MeloIosAudio *audio,
                                             const char *flat_positions_json);
/* Whole-state preparation returns the accepted snapshot or {"error":"..."}.
 * The preset bank is supplied by the same lesson/preparer as on Android. */
char *melo_ios_audio_prepare_snapshot_json(MeloIosAudio *audio, const char *snapshot_json,
                                            const char *presets_json, const char *reference_names_json);
void melo_ios_audio_submit_motion_sample(const MeloIosAudio *audio, int64_t timestamp_ns,
                                         uint8_t valid, float qw, float qx, float qy, float qz,
                                         uint8_t screen_quarter_turns);
void melo_ios_audio_set_shift_active(const MeloIosAudio *audio, uint8_t active);
uint8_t melo_ios_audio_blue_axis_consonance_cue(const MeloIosAudio *audio);
char *melo_ios_audio_motion_expression_snapshot_json(const MeloIosAudio *audio);

/* JSON route and receiver choices from the shared Rust selector. Returned
 * strings are owned by Rust and must be released with melo_ios_audio_string_free. */
char *melo_ios_audio_midi_port_routes_json(const char *name, const char *version,
                                           const char *route, const char *transport,
                                           const char *profiles_json);
char *melo_ios_audio_midi_port_options_json(const char *profiles_json);
/* Returns a JSON description, or {"error":"..."} when refused. */
char *melo_ios_audio_midi_port_open_json(MeloIosAudio *audio, const char *name,
                                         const char *version, const char *route,
                                         const char *transport, const char *profiles_json,
                                         const char *receiver_json);
/* Each take returns the packets collected since the previous take. Close
 * returns outstanding packets plus releases for every held note. */
char *melo_ios_audio_midi_port_take_json(MeloIosAudio *audio);
char *melo_ios_audio_midi_port_close_json(MeloIosAudio *audio);
/* The native Score session uses the shared performance projection. Status and
 * open return owned JSON, and connecting performs network work asynchronously. */
char *melo_ios_audio_score_open_json(MeloIosAudio *audio, const char *address);
char *melo_ios_audio_score_status_json(MeloIosAudio *audio);
void melo_ios_audio_score_close(MeloIosAudio *audio);
void melo_ios_audio_string_free(char *value);

/* AUv3 hosted-instrument selection and UMP output. component_id is Apple's
 * stable decimal type:subtype:manufacturer tuple; component_version is the
 * AVAudioUnitComponent numeric version. MIDI input flags come from the loaded
 * AUAudioUnit's available scheduling blocks and MIDI protocol. */
char *melo_ios_audio_auv3_open_json(MeloIosAudio *audio, uint64_t serial,
                                   const char *component_id, uint32_t component_version,
                                   uint8_t takes_midi_bytes, uint8_t takes_universal_midi_packets,
                                   const char *profiles_json);
/* Writes framed ordered UMP values: header low byte is UMP word count; bit 8
 * means after_note_on. Drain release output before closing. */
size_t melo_ios_audio_auv3_take(const MeloIosAudio *audio, uint64_t serial,
                                int32_t *words, size_t capacity);
void melo_ios_audio_auv3_release(const MeloIosAudio *audio, uint64_t serial);
/* Returns the number of omitted note starts. Call release, drain take, then close. */
uint64_t melo_ios_audio_auv3_close(MeloIosAudio *audio, uint64_t serial);

#ifdef __cplusplus
}
#endif
#endif

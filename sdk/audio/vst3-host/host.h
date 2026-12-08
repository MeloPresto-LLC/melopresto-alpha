/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0 */
#pragma once
#include <stdint.h>
#if defined(_WIN32)
#define MELO_HOST_API __declspec(dllexport)
#else
#define MELO_HOST_API __attribute__((visibility("default")))
#endif
#ifdef __cplusplus
extern "C" {
#endif
/* Reusable synchronous host for one plug-in format. This header is the one
 * interface of the VST3 host (sdk/audio/vst3-host) and of the CLAP host
 * (sdk/audio/clap-host); a caller loads the library for the plug-in's format.
 * All calls on one handle must be serialized.
 * Render on a preparation worker, never in an OS audio callback. Events and
 * parameters are already projected by the musical Kernel or the plug-in UI. */
typedef struct {
    int32_t kind; /* 1 note on, 2 note off, 3 note expression, 4 parameter, 5 MIDI controller, 6 MIDI bytes, 7 key-table write */
    int32_t offset;
    int32_t note_id;
    /* Key number; expression type (2 is tuning); parameter id; MIDI controller
     * (0-127, 128 channel pressure, 129 pitch bend); or, for kind 6, one MIDI
     * 1.0 message: status byte, then the two data bytes in bits 8-15 and 16-23.
     * For kind 7, the key number whose pitch is set. */
    int32_t pitch_or_type;
    double value; /* velocity, expression, normalized parameter or normalized controller */
    /* A note-on's tuning; for a tuning expression, the whole offset in cents;
     * for kind 7, the key's offset in cents from its 12-TET pitch. */
    double tuning_cents;
    int32_t channel; /* MIDI channel 0-15 of a note, of a MIDI controller or of a key-table write */
    int32_t reserved;
} MeloHostEvent;
typedef struct {
    uint32_t id;
    int32_t steps, flags;
    uint16_t title[128], units[128]; /* null-terminated UTF-16 */
    double value, default_value;
} MeloHostParameter;
MELO_HOST_API void* melo_host_open(const char* bundle_path, double sample_rate, int32_t block_size);
MELO_HOST_API int32_t melo_host_parameter_count(void* handle);
MELO_HOST_API int32_t melo_host_parameter_info(void* handle, int32_t index, uint32_t* id, int32_t* steps);
MELO_HOST_API int32_t melo_host_parameter(void* handle, int32_t index, MeloHostParameter* parameter);
MELO_HOST_API int32_t melo_host_input_channels(void* handle);
MELO_HOST_API int32_t melo_host_has_expression(void* handle, int32_t type);
/* The forms in which the plug-in takes notes: bit 0, its format's own note
 * events (kinds 1 to 3); bit 1, MIDI 1.0 bytes (kind 6). A host refuses an
 * event its format cannot carry: the VST3 host refuses kind 6, the CLAP host
 * refuses kind 5 and every expression but tuning. */
MELO_HOST_API int32_t melo_host_note_dialects(void* handle);
/* The name and version the plug-in states for itself, null-terminated UTF-8.
 * Returns 0 when either buffer is too small. */
MELO_HOST_API int32_t melo_host_identity(void* handle, char* name, int32_t name_capacity, char* version, int32_t version_capacity);
/* The parameter the plug-in maps to a MIDI controller on a channel
 * (IMidiMapping), read once when the plug-in opens. Returns 1 with the id,
 * 0 when the plug-in maps none, -1 on a bad argument. A kind 5 event is
 * written to this parameter. */
MELO_HOST_API int32_t melo_host_midi_parameter(void* handle, int32_t channel, int32_t controller, uint32_t* id);
/* Component state is opaque to the host. A null buffer queries its byte size. */
MELO_HOST_API int32_t melo_host_state(void* handle, uint8_t* bytes, int32_t capacity);
/* Restore only before the first process call. Synchronizes the controller. */
MELO_HOST_API int32_t melo_host_restore(void* handle, const uint8_t* bytes, int32_t size);
/* Optional stereo input feeds the main mono/stereo bus; other buses are silent. */
MELO_HOST_API int32_t melo_host_process(void* handle, int32_t frames, const MeloHostEvent* events, int32_t count, const float* input, float* interleaved);
MELO_HOST_API int32_t melo_host_latency(void* handle);
/* Give plug-ins time to act on what they defer to the application's main
 * message loop (OB-Xf 1.1 switches MPE on there, not in its process call).
 * On the main thread this runs that loop for the given time; on any other
 * thread it waits, so that a main loop the application runs can do the work.
 * 1 to 10000 milliseconds; anything else returns at once. */
MELO_HOST_API void melo_host_idle(int32_t milliseconds);
/* MTS-ESP is ODDSound's shared tuning table: one program, the master, sets
 * the pitch of each MIDI 1.0 key number, with a table per MIDI channel if it
 * chooses, and client synthesizers read it. These three calls are about this
 * process, not about one handle, and run off the audio thread.
 * melo_host_mts_master_available: 1 when ODDSound's library is installed and
 * no master is registered, so that this host could register; 0 otherwise.
 * melo_host_mts_master_register: registers this host as master, sets every
 * table to 12-TET, and turns on a table for each of channels 0 to
 * channels - 1 (1 to 16). Returns 1, or 0 with the reason in
 * melo_host_error. It never displaces a master that is already registered.
 * melo_host_mts_master_deregister: sets the tables back to 12-TET and
 * deregisters; a no-op when this host is not the master.
 * While this host is the master, an event of kind 7 sets one key's pitch in
 * one channel's table. It takes effect before the block it is in, so its
 * offset must be 0: the caller splits a block at the frame of the write. */
MELO_HOST_API int32_t melo_host_mts_master_available(void);
MELO_HOST_API int32_t melo_host_mts_master_register(int32_t channels);
MELO_HOST_API void melo_host_mts_master_deregister(void);
MELO_HOST_API void melo_host_close(void* handle);
MELO_HOST_API const char* melo_host_error(void);
#ifdef __cplusplus
}
#endif

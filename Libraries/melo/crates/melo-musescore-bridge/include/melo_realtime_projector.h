/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * Typed C interface to the MeloPresto shared projector, for an app that
 * hosts synthesizer plug-ins. The projector turns one note into the records
 * the host delivers to the plug-in; which records depends on what was
 * selected for that plug-in from its profile and its own report.
 *
 * Threads:
 *  - melo_realtime_projector_create and melo_realtime_projector_destroy run
 *    off the audio thread. Create may read profile files.
 *  - melo_realtime_projector_project runs on the audio thread. It allocates
 *    nothing and takes no lock. One thread at a time uses a projector.
 *
 * The caller supplies each note's MIDI 1.0 key number and the note's offset
 * from that key's 12-TET pitch in cents; the MeloPresto Kernel computes both.
 * A note start may also state the note's generators from Re (nGen), which
 * the Kernel gives; one mode needs them.
 */

#ifndef MELO_REALTIME_PROJECTOR_H
#define MELO_REALTIME_PROJECTOR_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MeloRealtimeProjector MeloRealtimeProjector;

/* MeloProjectorPlan.mode */
#define MELO_PROJECTOR_MODE_VST3_TUNING_EXPRESSION 1u
#define MELO_PROJECTOR_MODE_VST3_NOTE_ON_TUNING 2u
#define MELO_PROJECTOR_MODE_MPE 3u
#define MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY 4u
/* CLAP note-on, then a CLAP tuning note expression for the note id. */
#define MELO_PROJECTOR_MODE_CLAP_TUNING_EXPRESSION 5u
/* A tuning table per MIDI channel, which the host sets as MTS-ESP master
 * (MTS-ESP is ODDSound's shared tuning table, which one master program sets
 * and client synthesizers read). Each note goes on the channel of its
 * accidental class: channel index 0 natural notes, 1 single flats, 2 single
 * sharps, 3 double flats, 4 double sharps. A key-table write record comes
 * before a note-on whose key is not yet at the note's offset in that
 * channel's table. This mode is selected only when the report says the host
 * could register as master; the host then registers before the first note,
 * sets every table to 12-TET, turns on a table for each of the channels, and
 * deregisters when it stops. A note start that states no generators is
 * refused with MELO_PROJECTOR_ACCIDENTAL_CLASS_UNKNOWN. */
#define MELO_PROJECTOR_MODE_KEY_TABLE_PER_ACCIDENTAL_CLASS 6u

/* The channels whose tables that mode writes: channel indexes 0 through 4. */
#define MELO_PROJECTOR_KEY_TABLE_CHANNELS 5u

/* MeloProjectorPluginReport.format */
#define MELO_PROJECTOR_FORMAT_VST3 1u
#define MELO_PROJECTOR_FORMAT_CLAP 2u

/* MeloProjectorPlan.note_transport: how the host hands the records over. */
/* The format's own note events. */
#define MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS 1u
/* MIDI 1.0 bytes on the plug-in's note port: every record goes through
 * melo_realtime_projector_midi1. */
#define MELO_PROJECTOR_TRANSPORT_MIDI_BYTES 2u

/* MeloProjectorPlan.note_identity: how the plug-in tells notes apart. */
#define MELO_PROJECTOR_IDENTITY_UNKNOWN 0u
#define MELO_PROJECTOR_IDENTITY_NOTE_ID 1u
#define MELO_PROJECTOR_IDENTITY_CHANNEL_AND_KEY 2u
#define MELO_PROJECTOR_IDENTITY_KEY 3u

/* MeloProjectorInput.kind */
#define MELO_PROJECTOR_INPUT_SETUP 0u
#define MELO_PROJECTOR_INPUT_NOTE_START 1u
#define MELO_PROJECTOR_INPUT_NOTE_END 2u
#define MELO_PROJECTOR_INPUT_PITCH_CHANGE 3u
#define MELO_PROJECTOR_INPUT_RESET 4u

/* MeloProjectorRecord.kind */
#define MELO_PROJECTOR_RECORD_NOTE_ON 1u
#define MELO_PROJECTOR_RECORD_NOTE_OFF 2u
/* A tuning note expression for note_id. tuning_cents is the whole offset in
 * cents: a CLAP host sends tuning_cents / 100. value is the same offset as
 * VST3's normalized value. */
#define MELO_PROJECTOR_RECORD_TUNING_EXPRESSION 3u
/* A MIDI 1.0 controller on a channel; value is 0 through 1. The host writes
 * it to the parameter the plug-in maps to (channel, controller) through
 * IMidiMapping. Controller 128 is channel pressure, 129 pitch bend. */
#define MELO_PROJECTOR_RECORD_MIDI_CONTROLLER_WRITE 4u
/* Sets one key's pitch in one channel's tuning table: key_number on channel
 * sounds tuning_cents from that key's 12-TET pitch. The host, as MTS-ESP
 * master, sets that entry at the record's instant, before the records that
 * follow it. It is not a MIDI message. */
#define MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE 5u

/* Status of melo_realtime_projector_project. */
#define MELO_PROJECTOR_OK 0
#define MELO_PROJECTOR_OUTPUT_TOO_SMALL 1
#define MELO_PROJECTOR_VOICE_TOKEN_INVALID 2
#define MELO_PROJECTOR_VOICE_ALREADY_SOUNDING 3
#define MELO_PROJECTOR_VOICE_UNKNOWN 4
#define MELO_PROJECTOR_VOICE_CAPACITY_EXHAUSTED 5
#define MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE 6
#define MELO_PROJECTOR_CENTS_OUT_OF_RANGE 7
#define MELO_PROJECTOR_STRENGTH_OUT_OF_RANGE 8
#define MELO_PROJECTOR_HELD_NOTE_PITCH_CHANGE_UNSUPPORTED 9
#define MELO_PROJECTOR_INVALID_ARGUMENT 10
#define MELO_PROJECTOR_PANIC 11
/* Key-table mode: the note start states no generators from Re, or generators
 * outside the note-class range. The host leaves the note out. */
#define MELO_PROJECTOR_ACCIDENTAL_CLASS_UNKNOWN 12
/* Key-table mode: the entry for this key of this channel cannot take the
 * offset asked for. At a note start a sounding note holds it at another
 * offset; at a pitch change another note, with other generators from Re,
 * sounds there too. The host leaves the note, or the pitch change, out. Two
 * notes with the same generators on one key of one channel are one note
 * sounded twice: the first one's pitch change returns the key-table write
 * and the other's returns no record. */
#define MELO_PROJECTOR_KEY_TABLE_ENTRY_IN_USE 13

/* The most records one setup can produce: the capacity that always fits. */
#define MELO_PROJECTOR_SETUP_RECORDS 96u
#define MELO_PROJECTOR_PROFILE_ID_CAPACITY 64

/* What the host observed about the plug-in it loaded. Fields of the other
 * format are zero. mts_esp_master_available is for either format and is
 * about the host's process: not zero when ODDSound's MTS-ESP library is
 * installed and no other master is registered. */
typedef struct MeloProjectorPluginReport {
    uint32_t format;
    uint32_t vst3_lists_tuning_expression; /* VST3: lists the tuning note expression */
    uint32_t vst3_maps_midi_pitch_bend;    /* VST3: maps a parameter to MIDI pitch bend on channel index 1 (IMidiMapping) */
    uint32_t clap_takes_note_events;       /* CLAP: the note port takes CLAP note events */
    uint32_t clap_takes_midi_bytes;        /* CLAP: the note port takes MIDI 1.0 bytes */
    uint32_t mts_esp_master_available;     /* either format: the host could register as MTS-ESP master now */
} MeloProjectorPluginReport;

typedef struct MeloProjectorPlan {
    uint32_t mode;
    uint32_t note_identity;
    uint32_t note_transport;
    /* The matching profile's id, NUL-terminated; empty when none matched. */
    char profile_id[MELO_PROJECTOR_PROFILE_ID_CAPACITY];
} MeloProjectorPlan;

typedef struct MeloProjectorInput {
    uint32_t kind;
    int32_t key_number; /* MIDI 1.0 key number, 0 through 127 */
    uint64_t voice;     /* not zero; unique among sounding notes */
    double cents;       /* offset from the key's 12-TET pitch */
    float strength;     /* 0 through 1 */
    uint16_t has_generators_from_re; /* not zero: generators_from_re is stated */
    int16_t generators_from_re;      /* a note start's generators from Re (nGen), from the Kernel */
} MeloProjectorInput;

typedef struct MeloProjectorRecord {
    double value;
    uint32_t kind;
    uint32_t after_note_on; /* not zero: deliver one sample after the note-on */
    int32_t note_id;
    float tuning_cents;     /* note-on: the VST3 tuning field; tuning expression: the whole offset; key-table write: the key's offset */
    float velocity;
    int16_t channel;
    int16_t key_number;
    int16_t controller;
    int16_t reserved;
} MeloProjectorRecord;

#ifdef __cplusplus
static_assert(sizeof(MeloProjectorInput) == 32, "MeloProjectorInput layout");
static_assert(sizeof(MeloProjectorRecord) == 40, "MeloProjectorRecord layout");
static_assert(sizeof(MeloProjectorPluginReport) == 24, "MeloProjectorPluginReport layout");
static_assert(sizeof(MeloProjectorPlan) == 76, "MeloProjectorPlan layout");
#else
_Static_assert(sizeof(MeloProjectorInput) == 32, "MeloProjectorInput layout");
_Static_assert(sizeof(MeloProjectorRecord) == 40, "MeloProjectorRecord layout");
_Static_assert(sizeof(MeloProjectorPluginReport) == 24, "MeloProjectorPluginReport layout");
_Static_assert(sizeof(MeloProjectorPlan) == 76, "MeloProjectorPlan layout");
#endif

/* Select for one hosted plug-in and prepare its projector. profiles_folder
 * may be NULL (no profiles). report says which format the plug-in is and what
 * the host observed about its note input. Returns NULL on failure with the
 * reason in error (NUL-terminated UTF-8, at most error_capacity bytes). plan
 * may be NULL. */
MeloRealtimeProjector* melo_realtime_projector_create(const char* profiles_folder,
                                                      const char* plugin_name,
                                                      const char* plugin_version,
                                                      const MeloProjectorPluginReport* report,
                                                      MeloProjectorPlan* plan,
                                                      char* error,
                                                      uint32_t error_capacity);

/* Release a projector. NULL is a safe no-op. */
void melo_realtime_projector_destroy(MeloRealtimeProjector* projector);

/* One event becomes ordered records in out. count receives the number
 * written, or with MELO_PROJECTOR_OUTPUT_TOO_SMALL the number needed. On any
 * status but MELO_PROJECTOR_OK nothing has changed. */
int32_t melo_realtime_projector_project(MeloRealtimeProjector* projector,
                                        const MeloProjectorInput* input,
                                        MeloProjectorRecord* out,
                                        uint32_t capacity,
                                        uint32_t* count);

/* One record as the MIDI 1.0 message that carries it, for a plan whose
 * note_transport is MELO_PROJECTOR_TRANSPORT_MIDI_BYTES. Audio thread: no
 * allocation, no lock. bytes has room for three; length receives the number
 * written, 0 on any status but MELO_PROJECTOR_OK. A tuning note expression
 * and a key-table write are not MIDI 1.0 messages and return
 * MELO_PROJECTOR_INVALID_ARGUMENT. The caller keeps the records' order and their after_note_on timing. */
int32_t melo_realtime_projector_midi1(const MeloProjectorRecord* record, uint8_t* bytes, uint32_t* length);

#ifdef __cplusplus
}
#endif

#endif /* MELO_REALTIME_PROJECTOR_H */

/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * melo-musescore-bridge — the C ABI over the MeloPresto Kernel for the MuseScore
 * fork (MeloStaff Milestone 1, Decisions 1a/2a, owner-resolved 2026-08-13).
 *
 * Exactly three roles cross this boundary; every musical fact travels as
 * JSON derived by the Kernel. Transport-only declarations — no Kernel
 * types appear here by design.
 *
 * Contract:
 *  - melo_musescore_bridge_request never returns NULL and never lets a
 *    Rust panic unwind into the caller; errors arrive as the JSON envelope
 *    {"ok": false, "error": "..."}; successes as {"ok": true, "result": ...}.
 *  - The request is a NUL-terminated UTF-8 JSON envelope
 *    {"abi": 2, "op": "...", ...}.
 *  - Every returned string must be released exactly once through
 *    melo_musescore_bridge_free; passing NULL there is a safe no-op.
 */

#ifndef MELO_MUSESCORE_BRIDGE_H
#define MELO_MUSESCORE_BRIDGE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Role 1: the ABI-version query. This header describes version 2. */
uint32_t melo_musescore_bridge_abi_version(void);

/* Role 2: the single versioned aggregate JSON request/response call. */
char* melo_musescore_bridge_request(const char* request_json);

/* Role 3: release a string returned by melo_musescore_bridge_request. */
void melo_musescore_bridge_free(char* result);

#ifdef __cplusplus
}
#endif

#endif /* MELO_MUSESCORE_BRIDGE_H */

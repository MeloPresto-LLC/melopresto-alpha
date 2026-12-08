// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

/** One fixed mapping preserves Android's original millisecond quantization.
 * Re-estimating the offset per event can reverse equal source timestamps at a
 * millisecond boundary. Both clocks stop in device sleep (Android SystemClock).
 */
internal class InputEventClock(nanoNow:()->Long,private val uptimeNow:()->Long) {
    private val originNs=nanoNow()-uptimeNow()*1_000_000L
    fun capture(eventUptimeMs:Long):Long {require(eventUptimeMs>=0);return originNs+eventUptimeMs*1_000_000L}
    fun now():Long=capture(uptimeNow())
}

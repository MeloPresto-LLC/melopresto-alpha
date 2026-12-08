// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer
import kotlin.test.*
class InputEventClockTest {
    @Test fun sameOriginalMillisecondCannotReverseAtACallbackClockBoundary() {
        var ns=1_000_999_000L;var uptime=1000L
        val clock=InputEventClock({ns},{uptime})
        val attack=clock.capture(1000)
        ns=1_001_001_000;uptime=1001
        val release=clock.capture(1000)
        assertEquals(attack,release,"Original equal timestamps must remain equal, independent of dispatch phase")
        ns=1_020_555_000;uptime=1020
        assertEquals(attack+1_000_000,clock.capture(1001),"Dispatch delay must not retimestamp the original event")
    }
}

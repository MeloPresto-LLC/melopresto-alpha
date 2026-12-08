// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals

class AppSeparationTest {
    @Test
    fun gameAndSessionClassesAreNotInTheOrdinaryApp() {
        assertEquals(false, GameFeature.available)
        assertEquals(false, GameFeature.standalone)
        assertEquals("com.melopresto.jammer", BuildConfig.APPLICATION_ID)
        for (name in listOf(
            "org.melopresto.jammer.PhoneGameController",
            "org.melopresto.jammer.PhoneMidiLink",
            "org.melopresto.jammer.PhoneGameScreenKt",
            "org.melopresto.connection.PerformanceSession",
        )) {
            assertEquals(false, runCatching { Class.forName(name) }.isSuccess, name)
        }
    }
}

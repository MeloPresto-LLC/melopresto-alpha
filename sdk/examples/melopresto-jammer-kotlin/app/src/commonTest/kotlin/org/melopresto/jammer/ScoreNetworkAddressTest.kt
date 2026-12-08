// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals

class ScoreNetworkAddressTest {
    @Test
    fun enterMacHostnameOrAddressWithOptionalPort() {
        assertEquals("studio.local:5504", scoreNetworkAddress(" studio.local "))
        assertEquals("192.168.1.4:5508", scoreNetworkAddress("192.168.1.4:5508"))
        assertEquals("[fd00::1]:5504", scoreNetworkAddress("fd00::1"))
        assertEquals("[fd00::1]:5504", scoreNetworkAddress("[fd00::1]"))
        assertEquals("[fd00::1]:5508", scoreNetworkAddress("[fd00::1]:5508"))
        assertEquals("", scoreNetworkAddress(" "))
    }
}

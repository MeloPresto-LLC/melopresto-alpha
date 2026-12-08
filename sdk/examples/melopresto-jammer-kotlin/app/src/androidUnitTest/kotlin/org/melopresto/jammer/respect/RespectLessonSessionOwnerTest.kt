// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class RespectLessonSessionOwnerTest {
    @Test
    fun replacementAndExactLessonDisposalCloseOnlyTheOwnedClient() {
        val owner = RespectLessonSessionOwner<FakeClient>()
        val firstClient = FakeClient()
        val first = owner.replace("first.melosong", firstClient)
        val secondClient = FakeClient()
        val second = owner.replace("second.melosong", secondClient)

        assertTrue(firstClient.closed)
        assertFalse(owner.finish(first.id))
        assertFalse(secondClient.closed)
        assertTrue(owner.finish(second.id))
        assertTrue(secondClient.closed)
    }

    private class FakeClient : AutoCloseable {
        var closed = false

        override fun close() {
            closed = true
        }
    }
}

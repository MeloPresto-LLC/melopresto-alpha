// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import org.melopresto.jammer.aaphost.ScreenReply

/** A reply from another app is read without trusting it: nothing in it may throw on MeloPresto Jammer's main thread. */
class ScreenReplyTest {
    /** Stands for the screen class (SurfaceControlViewHost.SurfacePackage), which a JVM test cannot make. */
    private class Screen

    private open class Values(private val values: Map<String, Any?>) : ScreenReply.Source {
        override fun has(key: String) = values.containsKey(key)
        override fun getInt(key: String, fallback: Int) = (values[key] as? Int) ?: fallback
        override fun getParcelable(key: String): Any? = values[key]
    }

    @Test
    fun aScreenOfAnotherKindIsRefusedAndNotTaken() {
        // A Bundle, or any other parcelable, under the screen's key.
        val reply = ScreenReply.read(Values(mapOf("instanceId" to 7, "surfacePackage" to hashMapOf("a" to 1))), 7, Screen::class.java)
        assertEquals(ScreenReply.Kind.UNREADABLE, reply.kind)
        assertNull(reply.surfacePackage)
        assertTrue(reply.problem.contains("not a screen"))
    }

    @Test
    fun aReplyThatThrowsWhenReadIsUnreadableAndThrowsNothing() {
        val throwsOnHas = object : Values(emptyMap()) {
            override fun has(key: String): Boolean = throw RuntimeException("Parcel android.os.Parcel: Unmarshalling unknown type code")
        }
        assertEquals(ScreenReply.Kind.UNREADABLE, ScreenReply.read(throwsOnHas, 7, Screen::class.java).kind)
        val throwsOnScreen = object : Values(mapOf("instanceId" to 7)) {
            override fun getParcelable(key: String): Any? = throw ClassCastException("not a SurfacePackage")
        }
        val reply = ScreenReply.read(throwsOnScreen, 7, Screen::class.java)
        assertEquals(ScreenReply.Kind.UNREADABLE, reply.kind)
        assertTrue(reply.problem.contains("not a SurfacePackage"))
    }

    @Test
    fun aScreenOfTheRightKindIsTakenWithItsSession() {
        val screen = Screen()
        val reply = ScreenReply.read(Values(mapOf("instanceId" to 7, "guiSessionId" to 3, "surfacePackage" to screen)), 7, Screen::class.java)
        assertEquals(ScreenReply.Kind.SURFACE, reply.kind)
        assertSame(screen, reply.surfacePackage)
        assertEquals(3, reply.guiSessionId)
    }

    @Test
    fun sizesAreReadAndRepliesForAnotherInstanceAreIgnored() {
        val preferred = ScreenReply.read(Values(mapOf("preferredWidth" to 2225, "preferredHeight" to 1387)), 7, Screen::class.java)
        assertEquals(ScreenReply.Kind.PREFERRED_SIZE, preferred.kind)
        assertEquals(2225, preferred.width)
        assertEquals(1387, preferred.height)
        val content = ScreenReply.read(Values(mapOf("opcode" to 5, "instanceId" to 7, "contentWidth" to 100, "contentHeight" to 50)), 7, Screen::class.java)
        assertEquals(ScreenReply.Kind.CONTENT_SIZE, content.kind)
        assertEquals(ScreenReply.Kind.IGNORED, ScreenReply.read(Values(mapOf("instanceId" to 8, "surfacePackage" to Screen())), 7, Screen::class.java).kind)
        assertEquals(ScreenReply.Kind.IGNORED, ScreenReply.read(Values(mapOf("opcode" to 6, "instanceId" to 7)), 7, Screen::class.java).kind, "a request for focus")
    }
}

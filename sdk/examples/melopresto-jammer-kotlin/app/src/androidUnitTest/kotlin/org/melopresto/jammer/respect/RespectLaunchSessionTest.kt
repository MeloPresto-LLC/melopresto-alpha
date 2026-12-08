// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class RespectLaunchSessionTest {
    @Test
    fun parsesBoundAuthenticatedLaunch() {
        val session = RespectLaunchParser.parse(
            launchUrl(),
        )

        assertEquals("https://lrs.example/xapi/", session.endpoint)
        assertEquals("org.respect.testkit.runtime", session.xapiIpcPackage)
        assertEquals("control", session.actor.getJSONObject("account").getString("name"))
        assertEquals("real-lesson", session.lessonSlug)
        assertEquals(
            "https://canapp.example/melopresto-jammer/launch/real-lesson",
            session.acquisitionUrl,
        )
    }

    @Test
    fun rejectsActorThatDoesNotMatchBasicAccount() {
        val wrongActor = """{"objectType":"Agent","account":{"homePage":"https://accounts.example","name":"other"}}"""

        assertFailsWith<IllegalArgumentException> {
            RespectLaunchParser.parse(
                launchUrl(actor = wrongActor),
            )
        }
    }

    @Test
    fun rejectsActivityThatDoesNotMatchAcquiredLesson() {
        assertFailsWith<IllegalArgumentException> {
            RespectLaunchParser.parse(
                launchUrl(activityId = "https://melopresto.com/lessons/melopresto-jammer/other"),
            )
        }
    }

    private fun launchUrl(
        actor: String = """{"objectType":"Agent","account":{"homePage":"https://accounts.example","name":"control"}}""",
        activityId: String = "https://melopresto.com/lessons/melopresto-jammer/real-lesson",
    ): String {
        val auth = "Basic " + Base64.getEncoder().encodeToString(
            "control:unit-test".toByteArray(StandardCharsets.UTF_8),
        )
        val parameters = linkedMapOf(
            "endpoint" to "https://lrs.example/xapi/",
            "auth" to auth,
            "actor" to actor,
            "activity_id" to activityId,
            "xapiIpcPackage" to "org.respect.testkit.runtime",
        )
        return "https://canapp.example/melopresto-jammer/launch/real-lesson?" +
            parameters.entries.joinToString("&") { (key, value) ->
                "$key=${URLEncoder.encode(value, StandardCharsets.UTF_8.name())}"
            }
    }
}

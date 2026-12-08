// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.util.UUID
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import org.melopresto.jammer.lesson.LessonPhase
import org.melopresto.jammer.lesson.LessonSnapshot
import org.json.JSONObject

class RespectStatementFactoryTest {
    @Test
    fun completionUsesFactualBoundedScoreAndOmitsSuccess() {
        val statement = RespectStatementFactory.completion(
            session(),
            LessonSnapshot(LessonPhase.Results, 200, 2, 2, 2, 3, 3),
            UUID.randomUUID().toString(),
            "2026-07-28T00:00:00Z",
        )

        assertEquals(2.0 / 3.0, statement.getJSONObject("result").getJSONObject("score").getDouble("scaled"))
        assertFalse(statement.getJSONObject("result").has("success"))
        assertEquals("https://lessons.example/one", statement.getJSONObject("object").getString("id"))
    }

    @Test
    fun zeroTotalProducesDefinedZeroScore() {
        val statement = RespectStatementFactory.completion(
            session(),
            LessonSnapshot(LessonPhase.Results, 0, 0, 0, 0, 0, 0),
            UUID.randomUUID().toString(),
            "2026-07-28T00:00:00Z",
        )

        assertEquals(0.0, statement.getJSONObject("result").getJSONObject("score").getDouble("scaled"))
    }

    private fun session() = RespectLaunchSession(
        endpoint = "https://lrs.example/xapi/",
        auth = "Basic ignored-in-factory",
        actor = JSONObject(
            """{"objectType":"Agent","account":{"homePage":"https://accounts.example","name":"control"}}""",
        ),
        activityId = "https://lessons.example/one",
        xapiIpcPackage = "org.respect.testkit.runtime",
        lessonSlug = "real-lesson",
        acquisitionUrl = "https://canapp.example/melopresto-jammer/launch/real-lesson",
    )
}

// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.util.UUID
import org.melopresto.jammer.lesson.LessonSnapshot
import org.json.JSONObject

object RespectStatementFactory {
    const val CompletedVerb = "https://w3id.org/xapi/adl/verbs/completed"
    const val VoidedVerb = "http://adlnet.gov/expapi/verbs/voided"

    fun completion(
        session: RespectLaunchSession,
        snapshot: LessonSnapshot,
        statementId: String,
        timestamp: String,
    ): JSONObject {
        require(isUuid(statementId)) { "statement identifier must be a UUID" }
        val scaled = if (snapshot.total > 0) {
            (snapshot.hits.toDouble() / snapshot.total).coerceIn(0.0, 1.0)
        } else {
            0.0
        }
        return JSONObject()
            .put("id", statementId)
            .put("actor", JSONObject(session.actor.toString()))
            .put("verb", JSONObject().put("id", CompletedVerb))
            .put("object", JSONObject().put("id", session.activityId))
            .put(
                "result",
                JSONObject()
                    .put("completion", true)
                    .put("score", JSONObject().put("scaled", scaled)),
            )
            .put("timestamp", timestamp)
    }

    fun voiding(
        session: RespectLaunchSession,
        targetStatementId: String,
        statementId: String,
        timestamp: String,
    ): JSONObject {
        require(isUuid(targetStatementId) && isUuid(statementId)) {
            "voiding identifiers must be UUIDs"
        }
        return JSONObject()
            .put("id", statementId)
            .put("actor", JSONObject(session.actor.toString()))
            .put("verb", JSONObject().put("id", VoidedVerb))
            .put(
                "object",
                JSONObject()
                    .put("objectType", "StatementRef")
                    .put("id", targetStatementId),
            )
            .put("timestamp", timestamp)
    }

    private fun isUuid(value: String): Boolean =
        runCatching { UUID.fromString(value) }.isSuccess
}

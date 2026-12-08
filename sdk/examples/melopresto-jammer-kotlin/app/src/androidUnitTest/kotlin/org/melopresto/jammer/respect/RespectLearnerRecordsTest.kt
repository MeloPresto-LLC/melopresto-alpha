// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.time.Instant
import java.util.UUID
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.melopresto.jammer.lesson.LessonPhase
import org.melopresto.jammer.lesson.LessonSnapshot
import org.json.JSONArray
import org.json.JSONObject

class RespectLearnerRecordsTest {
    @Test
    fun completionOutboxKeepsOneExactStatementAcrossRetriesAndProcessReload() {
        val store = InMemoryAttemptStore()
        val firstLedger = RespectAttemptLedger(store)
        val statementId = UUID.randomUUID().toString()
        val first = firstLedger.recordCompletion("session", "attempt-1") {
            completion(statementId, 0.75).toString()
        }

        val reloaded = RespectAttemptLedger(store)
        val repeated = reloaded.recordCompletion("session", "attempt-1") {
            completion(UUID.randomUUID().toString(), 0.10).toString()
        }

        assertEquals(first, repeated)
        assertEquals(listOf(first), reloaded.pending("session"))
        reloaded.reconcileStored("session", setOf(statementId))
        assertTrue(reloaded.pending("session").isEmpty())
        assertEquals(RespectAttemptState.Stored, reloaded.record(statementId)?.state)
    }

    @Test
    fun voidingTargetsARealStoredCompletionAndRemovesItFromActiveHistory() {
        val ledger = RespectAttemptLedger(InMemoryAttemptStore())
        val completionId = UUID.randomUUID().toString()
        val completion = ledger.recordCompletion("session", "attempt-1") {
            completion(completionId, 1.0).toString()
        }
        ledger.markStored(completion.statementId)
        val voidingId = UUID.randomUUID().toString()

        val voiding = ledger.recordVoiding("session", completion.statementId) {
            JSONObject()
                .put("id", voidingId)
                .put("verb", JSONObject().put("id", RespectStatementFactory.VoidedVerb))
                .put(
                    "object",
                    JSONObject()
                        .put("objectType", "StatementRef")
                        .put("id", completion.statementId),
                )
                .toString()
        }

        assertEquals(completion.statementId, voiding.targetStatementId)
        ledger.markStored(voiding.statementId)
        assertEquals(RespectAttemptState.Voided, ledger.record(completion.statementId)?.state)
        assertNull(ledger.latestActiveCompletion("session"))
    }

    @Test
    fun localOutboxRejectsConflictingReuseOfAStatementIdentifier() {
        val ledger = RespectAttemptLedger(InMemoryAttemptStore())
        val statementId = UUID.randomUUID().toString()
        ledger.recordCompletion("session", "attempt-1") {
            completion(statementId, 1.0).toString()
        }

        assertFailsWith<IllegalArgumentException> {
            ledger.recordCompletion("session", "attempt-2") {
                completion(statementId, 0.25).toString()
            }
        }
    }

    @Test
    fun historyQueriesServeReconciliationDisplayAndExactVerification() {
        val session = session()
        val queries = RespectHistoryQueries.forSession(
            session,
            Instant.parse("2026-07-28T12:00:00Z"),
        )

        assertEquals("ids", queries.identifiers.getValue("format").single())
        assertEquals("canonical", queries.liveHistory.getValue("format").single())
        assertEquals(session.actor.toString(), queries.liveHistory.getValue("agent").single())
        assertEquals(RespectStatementFactory.CompletedVerb, queries.liveHistory.getValue("verb").single())
        assertEquals(session.activityId, queries.liveHistory.getValue("activity").single())
        assertEquals("true", queries.liveHistory.getValue("related_agents").single())
        assertEquals("true", queries.liveHistory.getValue("related_activities").single())
        assertEquals("1970-01-01T00:00:00Z", queries.liveHistory.getValue("since").single())
        assertEquals("2026-07-28T12:00:00Z", queries.liveHistory.getValue("until").single())
        assertEquals("false", queries.liveHistory.getValue("ascending").single())
        assertEquals("20", queries.liveHistory.getValue("limit").single())

        val statementId = UUID.randomUUID().toString()
        assertEquals(statementId, RespectHistoryQueries.exact(statementId).getValue("statementId").single())
        assertEquals("exact", RespectHistoryQueries.exact(statementId).getValue("format").single())
        assertEquals(
            statementId,
            RespectHistoryQueries.voided(statementId).getValue("voidedStatementId").single(),
        )
    }

    @Test
    fun learnerHistoryUsesOnlyMatchingNonVoidingCompletionStatements() {
        val matching = completion(UUID.randomUUID().toString(), 0.75)
        val wrongActivity = completion(UUID.randomUUID().toString(), 1.0).apply {
            getJSONObject("object").put("id", "https://lessons.example/other")
        }
        val voiding = JSONObject()
            .put("id", UUID.randomUUID().toString())
            .put("verb", JSONObject().put("id", RespectStatementFactory.VoidedVerb))
            .put("object", JSONObject().put("objectType", "StatementRef").put("id", matching.getString("id")))
        val result = JSONObject()
            .put("statements", org.json.JSONArray().put(matching).put(wrongActivity).put(voiding))
            .put("more", JSONObject.NULL)

        val history = RespectLearnerHistory.parse(result.toString(), session().activityId)

        assertEquals(1, history.attempts.size)
        assertEquals(0.75, history.bestScaledScore)
        assertEquals(matching.getString("id"), history.attempts.single().statementId)
    }

    @Test
    fun repositoryRetriesExactStatementThenRetrievesAndVoidsRealStoredAttempt() {
        val store = InMemoryAttemptStore()
        val transport = FakeXapiTransport()
        val scheduler = FakeRetryScheduler()
        val histories = mutableListOf<RespectLearnerHistory>()
        val repository = RespectLearnerRecordRepository(
            session = session(),
            ledger = RespectAttemptLedger(store),
            transport = transport,
            retryScheduler = scheduler,
            now = { Instant.parse("2026-07-28T12:00:00Z") },
            onHistoryChanged = histories::add,
        )

        assertTrue(repository.start())
        assertEquals("ids", transport.gets.single().query.getValue("format").single())
        assertEquals("canonical", transport.observations.single().query.getValue("format").single())
        transport.gets.single().respond(200, """{"statements":[],"more":null}""")
        repository.reportCompletion(
            "attempt-1",
            LessonSnapshot(LessonPhase.Results, 300, 0, 0, 3, 4, 4),
        )
        val firstPost = transport.posts.single()
        assertTrue(scheduler.scheduled)
        scheduler.run()
        val retriedPost = transport.posts.last()
        assertEquals(firstPost.body, retriedPost.body)
        val completionId = JSONArray(firstPost.body).getJSONObject(0).getString("id")
        retriedPost.respond(200, JSONArray().put(completionId).toString())

        val exact = transport.gets.single {
            it.query["statementId"]?.singleOrNull() == completionId
        }
        assertEquals(completionId, exact.query.getValue("statementId").single())
        exact.respond(
            200,
            JSONObject()
                .put("statements", JSONArray().put(JSONArray(firstPost.body).getJSONObject(0)))
                .put("more", JSONObject.NULL)
                .toString(),
        )
        assertEquals(1, histories.last().attempts.size)
        assertTrue(repository.voidLatestCompletion())
        val voidPost = transport.posts.last()
        val voidStatement = JSONArray(voidPost.body).getJSONObject(0)
        assertEquals(
            completionId,
            voidStatement.getJSONObject("object").getString("id"),
        )
        voidPost.respond(
            200,
            JSONArray().put(voidStatement.getString("id")).toString(),
        )
        val voidedGet = transport.gets.single {
            it.query["voidedStatementId"]?.singleOrNull() == completionId
        }
        assertEquals(
            completionId,
            voidedGet.query.getValue("voidedStatementId").single(),
        )
        voidedGet.respond(
            200,
            JSONObject()
                .put("statements", JSONArray().put(JSONArray(firstPost.body).getJSONObject(0)))
                .put("more", JSONObject.NULL)
                .toString(),
        )
        assertTrue(histories.last().attempts.isEmpty())

        repository.close()
        assertTrue(transport.closed)
        assertTrue(transport.observations.single().closed)
    }

    private fun completion(statementId: String, scaled: Double): JSONObject =
        RespectStatementFactory.completion(
            session(),
            org.melopresto.jammer.lesson.LessonSnapshot(
                org.melopresto.jammer.lesson.LessonPhase.Results,
                0,
                0,
                0,
                (scaled * 4).toInt(),
                4,
                4,
            ),
            statementId,
            "2026-07-28T10:00:00Z",
        )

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

private class InMemoryAttemptStore : RespectAttemptStore {
    private var records = emptyList<RespectAttemptRecord>()

    override fun load(): List<RespectAttemptRecord> = records

    override fun save(records: List<RespectAttemptRecord>) {
        this.records = records
    }
}

private class FakeRetryScheduler : RespectRetryScheduler {
    var scheduled = false
    private var action: (() -> Unit)? = null

    override fun schedule(action: () -> Unit) {
        scheduled = true
        this.action = action
    }

    fun run() {
        scheduled = false
        action?.also { action = null }?.invoke()
    }

    override fun cancel() {
        scheduled = false
        action = null
    }
}

private class FakeXapiTransport : RespectXapiTransport {
    data class Post(
        val body: String,
        val callback: (RespectXapiResponse) -> Unit,
    ) {
        fun respond(status: Int, body: String?) {
            callback(RespectXapiResponse(status, body))
        }
    }

    data class Get(
        val query: Map<String, List<String>>,
        val callback: (RespectXapiResponse) -> Unit,
    ) {
        fun respond(status: Int, body: String?) {
            callback(RespectXapiResponse(status, body))
        }
    }

    data class Observation(
        val query: Map<String, List<String>>,
        val callback: (RespectXapiResponse) -> Unit,
        var closed: Boolean = false,
    )

    val posts = mutableListOf<Post>()
    val gets = mutableListOf<Get>()
    val observations = mutableListOf<Observation>()
    var closed = false

    override fun start(
        onReady: () -> Unit,
        onDisconnected: () -> Unit,
    ): Boolean {
        onReady()
        return true
    }

    override fun post(
        statementsJson: String,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean {
        posts += Post(statementsJson, onResponse)
        return true
    }

    override fun get(
        query: Map<String, List<String>>,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean {
        gets += Get(query, onResponse)
        return true
    }

    override fun observe(
        query: Map<String, List<String>>,
        onEmission: (RespectXapiResponse) -> Unit,
    ): RespectXapiSubscription {
        val observation = Observation(query, onEmission)
        observations += observation
        return RespectXapiSubscription { observation.closed = true }
    }

    override fun close() {
        closed = true
    }
}

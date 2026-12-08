// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.security.MessageDigest
import java.time.Instant
import java.util.UUID
import org.melopresto.jammer.lesson.LessonSnapshot
import org.json.JSONArray
import org.json.JSONObject

class RespectLearnerRecordRepository(
    private val session: RespectLaunchSession,
    private val ledger: RespectAttemptLedger,
    private val transport: RespectXapiTransport,
    private val retryScheduler: RespectRetryScheduler,
    private val now: () -> Instant = Instant::now,
    private val onHistoryChanged: (RespectLearnerHistory) -> Unit = {},
) : AutoCloseable {
    private val sessionKey = sessionKey(session)
    private val posting = linkedSetOf<String>()
    private var remoteHistory = RespectLearnerHistory()
    private var historySubscription: RespectXapiSubscription? = null
    private var closed = false

    fun start(): Boolean =
        transport.start(
            onReady = ::synchronize,
            onDisconnected = {
                posting.clear()
                historySubscription?.close()
                historySubscription = null
            },
        )

    fun reportCompletion(logicalAttemptId: String, snapshot: LessonSnapshot) {
        if (closed || snapshot.total < 0) return
        ledger.recordCompletion(sessionKey, logicalAttemptId) {
            RespectStatementFactory.completion(
                session = session,
                snapshot = snapshot,
                statementId = UUID.randomUUID().toString(),
                timestamp = now().toString(),
            ).toString()
        }
        publishHistory()
        flushPending()
    }

    fun voidLatestCompletion(): Boolean {
        if (closed) return false
        val target = ledger.latestActiveCompletion(sessionKey) ?: return false
        ledger.recordVoiding(sessionKey, target.statementId) {
            RespectStatementFactory.voiding(
                session = session,
                targetStatementId = target.statementId,
                statementId = UUID.randomUUID().toString(),
                timestamp = now().toString(),
            ).toString()
        }
        flushPending()
        return true
    }

    private fun synchronize() {
        if (closed) return
        val queries = RespectHistoryQueries.forSession(session, now())
        val identifiersStarted = transport.get(queries.identifiers) { response ->
            if (response.status == SuccessStatus && response.body != null) {
                runCatching {
                    RespectLearnerHistory.statementIds(response.body)
                }.onSuccess { ledger.reconcileStored(sessionKey, it) }
            }
            publishHistory()
            flushPending()
        }
        if (!identifiersStarted) {
            flushPending()
        }
        historySubscription?.close()
        historySubscription = transport.observe(queries.liveHistory) { response ->
            if (response.status == SuccessStatus && response.body != null) {
                runCatching {
                    RespectLearnerHistory.parse(response.body, session.activityId)
                }.onSuccess {
                    remoteHistory = it
                    publishHistory()
                }
            }
        }
        if (historySubscription == null) {
            retryScheduler.schedule(::synchronize)
        }
    }

    private fun flushPending() {
        if (closed) return
        val next = ledger.pending(sessionKey).firstOrNull {
            it.statementId !in posting
        } ?: return
        posting += next.statementId
        val body = JSONArray().put(JSONObject(next.statementJson)).toString()
        if (!transport.post(body) { response -> handlePostResponse(next, response) }) {
            posting -= next.statementId
            retryScheduler.schedule(::flushPending)
        } else {
            retryScheduler.schedule {
                if (posting.remove(next.statementId)) {
                    flushPending()
                }
            }
        }
    }

    private fun handlePostResponse(
        record: RespectAttemptRecord,
        response: RespectXapiResponse,
    ) {
        posting -= record.statementId
        retryScheduler.cancel()
        when (response.status) {
            SuccessStatus -> {
                val returnedIds = response.body?.let(::parsePostedIds).orEmpty()
                if (record.statementId !in returnedIds) {
                    retryScheduler.schedule(::flushPending)
                    return
                }
                ledger.markStored(record.statementId)
                verifyStored(record, conflictResolution = false)
                refreshHistory()
            }
            ConflictStatus -> {
                posting += record.statementId
                verifyStored(record, conflictResolution = true)
                publishHistory()
                return
            }
            else -> {
                retryScheduler.schedule(::flushPending)
                publishHistory()
                return
            }
        }
        publishHistory()
        flushPending()
    }

    private fun verifyStored(
        record: RespectAttemptRecord,
        conflictResolution: Boolean,
    ) {
        val query = if (conflictResolution) {
            RespectHistoryQueries.exact(record.statementId)
        } else if (record.kind == RespectAttemptKind.Voiding) {
            RespectHistoryQueries.voided(checkNotNull(record.targetStatementId))
        } else {
            RespectHistoryQueries.exact(record.statementId)
        }
        val started = transport.get(query) { response ->
            val matching = response.status == SuccessStatus &&
                response.body?.let {
                    if (conflictResolution) {
                        containsEquivalentStatement(it, record.statementJson)
                    } else {
                        containsStatement(
                            resultBody = it,
                            expected = if (record.kind == RespectAttemptKind.Voiding) {
                                checkNotNull(record.targetStatementId)
                            } else {
                                record.statementId
                            },
                        )
                    }
                } == true
            if (conflictResolution) {
                posting -= record.statementId
                if (matching) {
                    ledger.markStored(record.statementId)
                    refreshHistory()
                } else {
                    ledger.markConflict(record.statementId)
                }
                flushPending()
            }
            publishHistory()
        }
        if (!started) {
            retryScheduler.schedule {
                verifyStored(record, conflictResolution)
            }
        }
    }

    private fun refreshHistory() {
        val query = RespectHistoryQueries.forSession(session, now()).liveHistory
        val started = transport.get(query) { response ->
            if (response.status == SuccessStatus && response.body != null) {
                runCatching {
                    RespectLearnerHistory.parse(response.body, session.activityId)
                }.onSuccess {
                    remoteHistory = it
                    publishHistory()
                }
            }
        }
        if (!started) {
            retryScheduler.schedule(::refreshHistory)
        }
    }

    private fun publishHistory() {
        val visibleRemote = remoteHistory.without(ledger.voidedCompletionIds(sessionKey))
        onHistoryChanged(
            visibleRemote.mergedWith(
                ledger.localHistory(sessionKey, session.activityId),
            ),
        )
    }

    override fun close() {
        if (closed) return
        closed = true
        retryScheduler.cancel()
        historySubscription?.close()
        historySubscription = null
        posting.clear()
        transport.close()
    }

    private companion object {
        const val SuccessStatus = 200
        const val ConflictStatus = 409

        fun parsePostedIds(body: String): Set<String> {
            val values = JSONArray(body)
            return (0 until values.length()).mapNotNull { index ->
                values.optString(index).takeIf { value ->
                    runCatching { UUID.fromString(value) }.isSuccess
                }
            }.toSet()
        }

        fun containsStatement(resultBody: String, expected: String): Boolean {
            val statements = JSONObject(resultBody).optJSONArray("statements") ?: return false
            return (0 until statements.length()).any { index ->
                statements.optJSONObject(index)?.optString("id") == expected
            }
        }

        fun containsEquivalentStatement(
            resultBody: String,
            expectedJson: String,
        ): Boolean {
            val expected = JSONObject(expectedJson)
            val statements = JSONObject(resultBody).optJSONArray("statements") ?: return false
            return (0 until statements.length()).any { index ->
                val actual = statements.optJSONObject(index) ?: return@any false
                jsonContains(actual, expected)
            }
        }

        fun jsonContains(actual: JSONObject, expected: JSONObject): Boolean =
            expected.keys().asSequence().all { key ->
                when (val expectedValue = expected.get(key)) {
                    is JSONObject -> {
                        val actualValue = actual.optJSONObject(key)
                        actualValue != null && jsonContains(actualValue, expectedValue)
                    }
                    is JSONArray -> {
                        val actualValue = actual.optJSONArray(key)
                        actualValue != null &&
                            actualValue.length() == expectedValue.length() &&
                            (0 until expectedValue.length()).all { index ->
                                actualValue.get(index).toString() ==
                                    expectedValue.get(index).toString()
                            }
                    }
                    else -> actual.has(key) && actual.get(key) == expectedValue
                }
            }

        fun sessionKey(session: RespectLaunchSession): String {
            val bytes = (
                session.endpoint + "\n" +
                    session.actor.toString() + "\n" +
                    session.activityId
                ).toByteArray(Charsets.UTF_8)
            return MessageDigest.getInstance("SHA-256")
                .digest(bytes)
                .joinToString("") { "%02x".format(it) }
        }
    }
}

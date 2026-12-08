// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.time.Instant
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

enum class RespectAttemptKind {
    Completion,
    Voiding,
}

enum class RespectAttemptState {
    Pending,
    Stored,
    Voided,
    Conflict,
}

data class RespectAttemptRecord(
    val sessionKey: String,
    val logicalAttemptId: String,
    val statementId: String,
    val statementJson: String,
    val kind: RespectAttemptKind,
    val targetStatementId: String? = null,
    val state: RespectAttemptState = RespectAttemptState.Pending,
)

interface RespectAttemptStore {
    fun load(): List<RespectAttemptRecord>

    fun save(records: List<RespectAttemptRecord>)
}

class RespectAttemptLedger(private val store: RespectAttemptStore) {
    private val records = store.load().toMutableList()

    fun recordCompletion(
        sessionKey: String,
        logicalAttemptId: String,
        createStatement: () -> String,
    ): RespectAttemptRecord {
        records.singleOrNull {
            it.sessionKey == sessionKey &&
                it.logicalAttemptId == logicalAttemptId &&
                it.kind == RespectAttemptKind.Completion
        }?.let { return it }
        return append(
            sessionKey = sessionKey,
            logicalAttemptId = logicalAttemptId,
            statementJson = createStatement(),
            kind = RespectAttemptKind.Completion,
        )
    }

    fun recordVoiding(
        sessionKey: String,
        targetStatementId: String,
        createStatement: () -> String,
    ): RespectAttemptRecord {
        require(
            records.any {
                it.sessionKey == sessionKey &&
                    it.statementId == targetStatementId &&
                    it.kind == RespectAttemptKind.Completion &&
                    it.state == RespectAttemptState.Stored
            },
        ) {
            "voiding requires a stored completion from the active launch session"
        }
        records.singleOrNull {
            it.sessionKey == sessionKey &&
                it.targetStatementId == targetStatementId &&
                it.kind == RespectAttemptKind.Voiding &&
                it.state != RespectAttemptState.Conflict
        }?.let { return it }
        return append(
            sessionKey = sessionKey,
            logicalAttemptId = "void:$targetStatementId",
            statementJson = createStatement(),
            kind = RespectAttemptKind.Voiding,
            targetStatementId = targetStatementId,
        )
    }

    fun pending(sessionKey: String): List<RespectAttemptRecord> =
        records.filter {
            it.sessionKey == sessionKey && it.state == RespectAttemptState.Pending
        }

    fun record(statementId: String): RespectAttemptRecord? =
        records.singleOrNull { it.statementId == statementId }

    fun latestActiveCompletion(sessionKey: String): RespectAttemptRecord? =
        records.lastOrNull {
            it.sessionKey == sessionKey &&
                it.kind == RespectAttemptKind.Completion &&
                it.state == RespectAttemptState.Stored
        }

    fun markStored(statementId: String) {
        update(statementId, RespectAttemptState.Stored)
        val voiding = record(statementId)?.takeIf { it.kind == RespectAttemptKind.Voiding }
        voiding?.targetStatementId?.let { update(it, RespectAttemptState.Voided) }
    }

    fun markConflict(statementId: String) {
        update(statementId, RespectAttemptState.Conflict)
    }

    fun reconcileStored(sessionKey: String, statementIds: Set<String>) {
        val matches = records.filter {
            it.sessionKey == sessionKey &&
                it.state == RespectAttemptState.Pending &&
                it.statementId in statementIds
        }
        matches.forEach { markStored(it.statementId) }
    }

    fun localHistory(sessionKey: String, activityId: String): RespectLearnerHistory =
        RespectLearnerHistory.fromStatements(
            records.filter {
                it.sessionKey == sessionKey &&
                    it.kind == RespectAttemptKind.Completion &&
                    it.state == RespectAttemptState.Stored
            }.map { JSONObject(it.statementJson) },
            activityId,
        )

    fun voidedCompletionIds(sessionKey: String): Set<String> =
        records.filter {
            it.sessionKey == sessionKey &&
                it.kind == RespectAttemptKind.Completion &&
                it.state == RespectAttemptState.Voided
        }.mapTo(linkedSetOf()) { it.statementId }

    private fun append(
        sessionKey: String,
        logicalAttemptId: String,
        statementJson: String,
        kind: RespectAttemptKind,
        targetStatementId: String? = null,
    ): RespectAttemptRecord {
        val normalized = JSONObject(statementJson).toString()
        val statementId = JSONObject(normalized).getString("id")
        require(runCatching { UUID.fromString(statementId) }.isSuccess) {
            "xAPI statement identifier must be a UUID"
        }
        require(records.none { it.statementId == statementId }) {
            "xAPI statement identifier is already used by another local statement"
        }
        val record = RespectAttemptRecord(
            sessionKey = sessionKey,
            logicalAttemptId = logicalAttemptId,
            statementId = statementId,
            statementJson = normalized,
            kind = kind,
            targetStatementId = targetStatementId,
        )
        records += record
        persist()
        return record
    }

    private fun update(statementId: String, state: RespectAttemptState) {
        val index = records.indexOfFirst { it.statementId == statementId }
        if (index < 0 || records[index].state == state) return
        records[index] = records[index].copy(state = state)
        persist()
    }

    private fun persist() {
        store.save(records.takeLast(MaxStoredAttempts))
    }

    private companion object {
        const val MaxStoredAttempts = 100
    }
}

data class RespectHistoryQuerySet(
    val identifiers: Map<String, List<String>>,
    val liveHistory: Map<String, List<String>>,
)

object RespectHistoryQueries {
    fun forSession(session: RespectLaunchSession, now: Instant): RespectHistoryQuerySet {
        val common = linkedMapOf(
            "agent" to listOf(session.actor.toString()),
            "verb" to listOf(RespectStatementFactory.CompletedVerb),
            "activity" to listOf(session.activityId),
            "related_activities" to listOf("true"),
            "related_agents" to listOf("true"),
            "since" to listOf("1970-01-01T00:00:00Z"),
            "until" to listOf(now.toString()),
            "limit" to listOf("20"),
            "attachments" to listOf("false"),
            "ascending" to listOf("false"),
        )
        return RespectHistoryQuerySet(
            identifiers = common + ("format" to listOf("ids")),
            liveHistory = common + ("format" to listOf("canonical")),
        )
    }

    fun exact(statementId: String): Map<String, List<String>> =
        linkedMapOf(
            "statementId" to listOf(requireUuid(statementId)),
            "format" to listOf("exact"),
            "attachments" to listOf("false"),
        )

    fun voided(statementId: String): Map<String, List<String>> =
        linkedMapOf(
            "voidedStatementId" to listOf(requireUuid(statementId)),
            "format" to listOf("exact"),
            "attachments" to listOf("false"),
        )

    private fun requireUuid(value: String): String =
        UUID.fromString(value).toString()
}

data class RespectLearnerAttempt(
    val statementId: String,
    val scaledScore: Double,
    val timestamp: String?,
)

data class RespectLearnerHistory(
    val attempts: List<RespectLearnerAttempt> = emptyList(),
) {
    val bestScaledScore: Double
        get() = attempts.maxOfOrNull { it.scaledScore } ?: 0.0

    fun mergedWith(other: RespectLearnerHistory): RespectLearnerHistory =
        RespectLearnerHistory(
            (attempts + other.attempts)
                .associateBy { it.statementId }
                .values
                .sortedByDescending { it.timestamp.orEmpty() },
        )

    fun without(statementIds: Set<String>): RespectLearnerHistory =
        RespectLearnerHistory(attempts.filterNot { it.statementId in statementIds })

    companion object {
        fun parse(body: String, activityId: String): RespectLearnerHistory {
            val root = JSONObject(body)
            val statements = root.optJSONArray("statements") ?: JSONArray()
            return fromStatements(
                (0 until statements.length()).mapNotNull { index ->
                    statements.optJSONObject(index)
                },
                activityId,
            )
        }

        fun statementIds(body: String): Set<String> {
            val root = JSONObject(body)
            val statements = root.optJSONArray("statements") ?: JSONArray()
            return (0 until statements.length()).mapNotNull { index ->
                val value = statements.opt(index)
                when (value) {
                    is String -> value
                    is JSONObject -> value.optString("id").takeIf(String::isNotBlank)
                    else -> null
                }
            }.filter { runCatching { UUID.fromString(it) }.isSuccess }.toSet()
        }

        internal fun fromStatements(
            statements: List<JSONObject>,
            activityId: String,
        ): RespectLearnerHistory =
            RespectLearnerHistory(
                statements.mapNotNull { statement ->
                    val verb = statement.optJSONObject("verb")?.optString("id")
                    val statementActivity = statement.optJSONObject("object")?.optString("id")
                    if (
                        verb != RespectStatementFactory.CompletedVerb ||
                        statementActivity != activityId
                    ) {
                        return@mapNotNull null
                    }
                    val identifier = statement.optString("id")
                    if (runCatching { UUID.fromString(identifier) }.isFailure) {
                        return@mapNotNull null
                    }
                    RespectLearnerAttempt(
                        statementId = identifier,
                        scaledScore = statement
                            .optJSONObject("result")
                            ?.optJSONObject("score")
                            ?.optDouble("scaled", 0.0)
                            ?: 0.0,
                        timestamp = statement.optString("timestamp")
                            .takeIf(String::isNotBlank),
                    )
                },
            )
    }
}

data class RespectXapiResponse(
    val status: Int,
    val body: String?,
)

fun interface RespectXapiSubscription : AutoCloseable

interface RespectXapiTransport : AutoCloseable {
    fun start(
        onReady: () -> Unit,
        onDisconnected: () -> Unit,
    ): Boolean

    fun post(
        statementsJson: String,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean

    fun get(
        query: Map<String, List<String>>,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean

    fun observe(
        query: Map<String, List<String>>,
        onEmission: (RespectXapiResponse) -> Unit,
    ): RespectXapiSubscription?
}

interface RespectRetryScheduler : AutoCloseable {
    fun schedule(action: () -> Unit)

    fun cancel()

    override fun close() = cancel()
}

class RespectLessonSessionOwner<T : AutoCloseable> : AutoCloseable {
    data class Lease<T>(
        val id: Long,
        val lessonAssetName: String,
        val client: T,
    )

    private var nextId = 1L
    var current: Lease<T>? = null
        private set

    fun replace(lessonAssetName: String, client: T): Lease<T> {
        current?.client?.close()
        return Lease(nextId++, lessonAssetName, client).also { current = it }
    }

    fun finish(id: Long): Boolean {
        val lease = current?.takeIf { it.id == id } ?: return false
        current = null
        lease.client.close()
        return true
    }

    override fun close() {
        val lease = current
        current = null
        lease?.client?.close()
    }
}

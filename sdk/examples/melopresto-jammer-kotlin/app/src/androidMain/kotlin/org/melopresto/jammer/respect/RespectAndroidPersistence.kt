// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject

class RespectSharedPreferencesAttemptStore(context: Context) : RespectAttemptStore {
    private val preferences = context.getSharedPreferences(
        PreferencesName,
        Context.MODE_PRIVATE,
    )

    override fun load(): List<RespectAttemptRecord> {
        val values = runCatching {
            JSONArray(preferences.getString(RecordsKey, "[]"))
        }.getOrElse { JSONArray() }
        return (0 until values.length()).mapNotNull { index ->
            runCatching {
                val value = values.getJSONObject(index)
                RespectAttemptRecord(
                    sessionKey = value.getString("sessionKey"),
                    logicalAttemptId = value.getString("logicalAttemptId"),
                    statementId = value.getString("statementId"),
                    statementJson = value.getString("statementJson"),
                    kind = RespectAttemptKind.valueOf(value.getString("kind")),
                    targetStatementId = value.optString("targetStatementId")
                        .takeIf(String::isNotBlank),
                    state = RespectAttemptState.valueOf(value.getString("state")),
                )
            }.getOrNull()
        }
    }

    override fun save(records: List<RespectAttemptRecord>) {
        val values = JSONArray()
        records.forEach { record ->
            values.put(
                JSONObject()
                    .put("sessionKey", record.sessionKey)
                    .put("logicalAttemptId", record.logicalAttemptId)
                    .put("statementId", record.statementId)
                    .put("statementJson", record.statementJson)
                    .put("kind", record.kind.name)
                    .put("targetStatementId", record.targetStatementId ?: "")
                    .put("state", record.state.name),
            )
        }
        check(preferences.edit().putString(RecordsKey, values.toString()).commit()) {
            "unable to persist the xAPI attempt outbox"
        }
    }

    private companion object {
        const val PreferencesName = "respect-xapi-attempts"
        const val RecordsKey = "records"
    }
}

class RespectAndroidRetryScheduler(
    private val handler: Handler = Handler(Looper.getMainLooper()),
) : RespectRetryScheduler {
    private var attempts = 0
    private var pending: Runnable? = null

    override fun schedule(action: () -> Unit) {
        if (pending != null) return
        val delay = minOf(30_000L, 1_000L shl minOf(attempts, 5))
        attempts += 1
        pending = Runnable {
            pending = null
            action()
        }.also { handler.postDelayed(it, delay) }
    }

    override fun cancel() {
        pending?.let(handler::removeCallbacks)
        pending = null
        attempts = 0
    }
}

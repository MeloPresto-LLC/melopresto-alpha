// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.RemoteException

class RespectAndroidIpcTransport(
    private val context: Context,
    private val session: RespectLaunchSession,
) : RespectXapiTransport {
    private data class PendingRequest(
        val flow: Boolean,
        val onResponse: (RespectXapiResponse) -> Unit,
    )

    private var service: Messenger? = null
    private var bound = false
    private var nextRequestId = 1
    private val pending = linkedMapOf<Int, PendingRequest>()
    private val reply = Messenger(Handler(Looper.getMainLooper(), ::handleReply))
    private var onReady: () -> Unit = {}
    private var onDisconnected: () -> Unit = {}

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, binder: android.os.IBinder?) {
            service = Messenger(binder)
            onReady()
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            service = null
            pending.clear()
            onDisconnected()
        }
    }

    override fun start(
        onReady: () -> Unit,
        onDisconnected: () -> Unit,
    ): Boolean {
        this.onReady = onReady
        this.onDisconnected = onDisconnected
        if (bound) {
            if (service != null) onReady()
            return true
        }
        val intent = Intent(XapiAction)
            .setPackage(session.xapiIpcPackage)
            .putExtra(KeyClientPackage, context.packageName)
        bound = context.bindService(intent, connection, Context.BIND_AUTO_CREATE)
        return bound
    }

    override fun post(
        statementsJson: String,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean =
        send(
            operation = PostStatements,
            body = statementsJson,
            onResponse = onResponse,
        ) != null

    override fun get(
        query: Map<String, List<String>>,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Boolean =
        send(
            operation = GetStatements,
            query = query,
            onResponse = onResponse,
        ) != null

    override fun observe(
        query: Map<String, List<String>>,
        onEmission: (RespectXapiResponse) -> Unit,
    ): RespectXapiSubscription? {
        val requestId = send(
            operation = GetStatementsFlow,
            query = query,
            flow = true,
            onResponse = onEmission,
        ) ?: return null
        return RespectXapiSubscription {
            pending.remove(requestId)
            sendFlowCompletion(requestId)
        }
    }

    private fun send(
        operation: Int,
        body: String? = null,
        query: Map<String, List<String>> = emptyMap(),
        flow: Boolean = false,
        onResponse: (RespectXapiResponse) -> Unit,
    ): Int? {
        val destination = service ?: return null
        val requestId = nextRequestId++
        val data = Bundle().apply {
            putString(KeyEndpoint, session.endpoint)
            putString(KeyAuth, session.auth)
            putString(KeyClientPackage, context.packageName)
            body?.let { putString(KeyBody, it) }
            if (query.isNotEmpty()) {
                putBundle(
                    KeyQueryParams,
                    Bundle().apply {
                        query.forEach { (key, values) ->
                            putStringArray(key, values.toTypedArray())
                        }
                    },
                )
            }
        }
        val message = Message.obtain(null, WhatRequest, requestId, operation).apply {
            this.data = data
            replyTo = reply
        }
        pending[requestId] = PendingRequest(flow, onResponse)
        return try {
            destination.send(message)
            requestId
        } catch (_: RemoteException) {
            pending.remove(requestId)
            null
        }
    }

    private fun handleReply(message: Message): Boolean {
        if (message.what != WhatResponse && message.what != WhatFlowEmission) {
            return false
        }
        val request = pending[message.arg1] ?: return true
        if (!request.flow || message.what == WhatResponse) {
            pending.remove(message.arg1)
        }
        request.onResponse(
            RespectXapiResponse(
                status = message.data.getInt(KeyStatus, 0),
                body = message.data.getString(KeyBody),
            ),
        )
        return true
    }

    private fun sendFlowCompletion(requestId: Int) {
        try {
            service?.send(Message.obtain(null, WhatFlowCompletion, requestId, 0))
        } catch (_: RemoteException) {
            // Disconnection clears the transport state.
        }
    }

    override fun close() {
        pending.filterValues { it.flow }.keys.toList().forEach(::sendFlowCompletion)
        pending.clear()
        if (bound) {
            context.unbindService(connection)
        }
        bound = false
        service = null
        onReady = {}
        onDisconnected = {}
    }

    private companion object {
        const val XapiAction = "org.openeel.action.xapioveripc"
        const val WhatRequest = 1
        const val WhatResponse = 2
        const val WhatFlowEmission = 3
        const val WhatFlowCompletion = 4
        const val GetStatements = 1
        const val GetStatementsFlow = 2
        const val PostStatements = 3
        const val KeyBody = "body"
        const val KeyQueryParams = "queryParams"
        const val KeyEndpoint = "endpoint"
        const val KeyAuth = "auth"
        const val KeyClientPackage = "xapiIpcClientPackage"
        const val KeyStatus = "status"
    }
}

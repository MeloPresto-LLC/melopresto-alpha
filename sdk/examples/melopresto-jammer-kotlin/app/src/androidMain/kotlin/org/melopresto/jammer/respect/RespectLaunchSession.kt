// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.util.Base64
import org.melopresto.jammer.BuildConfig
import org.json.JSONObject

data class RespectLaunchSession(
    val endpoint: String,
    val auth: String,
    val actor: JSONObject,
    val activityId: String,
    val xapiIpcPackage: String,
    val lessonSlug: String,
    val acquisitionUrl: String,
)

object RespectLaunchParser {
    private val PackageName = Regex("^[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z0-9_]+)+$")
    private val AllowedParameters = setOf(
        "endpoint",
        "auth",
        "actor",
        "activity_id",
        "xapiIpcPackage",
    )

    fun parse(url: String): RespectLaunchSession {
        val launch = URI(url)
        require(launch.scheme == "https" && !launch.host.isNullOrBlank()) {
            "RESPECT launch must use HTTPS"
        }
        require(launch.path.startsWith(BuildConfig.RESPECT_LAUNCH_PATH_PREFIX)) {
            "RESPECT launch path is unsupported"
        }
        val lessonSlug = launch.path
            .removePrefix(BuildConfig.RESPECT_LAUNCH_PATH_PREFIX)
        require(
            lessonSlug.isNotBlank() &&
                "/" !in lessonSlug &&
                lessonSlug.matches(Regex("[a-z0-9]+(?:-[a-z0-9]+)*")),
        ) {
            "RESPECT launch lesson is invalid"
        }
        val parameters = parseQuery(launch.rawQuery)
        require(parameters.keys.all(AllowedParameters::contains)) {
            "RESPECT launch contains an unsupported parameter"
        }
        val endpoint = required(parameters, "endpoint")
        val auth = required(parameters, "auth")
        val actorText = required(parameters, "actor")
        val activityId = required(parameters, "activity_id")
        val servicePackage = required(parameters, "xapiIpcPackage")
        require(isHttps(endpoint)) { "xAPI endpoint must use HTTPS" }
        require(isHttps(activityId)) { "activity identifier must use HTTPS" }
        require(
            activityId ==
                "${BuildConfig.RESPECT_LESSON_IDENTIFIER_ROOT}/$lessonSlug",
        ) {
            "activity identifier does not match the acquired lesson"
        }
        require(PackageName.matches(servicePackage)) {
            "xAPI IPC package is invalid"
        }
        val accountName = basicAccountName(auth)
        val actor = JSONObject(actorText)
        require(actor.optString("objectType") == "Agent") {
            "launch actor must be an xAPI Agent"
        }
        val account = actor.optJSONObject("account")
            ?: throw IllegalArgumentException("launch actor account is required")
        require(isHttps(account.optString("homePage"))) {
            "launch actor account homePage must use HTTPS"
        }
        require(account.optString("name") == accountName) {
            "launch actor does not match the authenticated account"
        }
        return RespectLaunchSession(
            endpoint = endpoint,
            auth = auth,
            actor = actor,
            activityId = activityId,
            xapiIpcPackage = servicePackage,
            lessonSlug = lessonSlug,
            acquisitionUrl = URI(
                launch.scheme,
                launch.authority,
                launch.path,
                null,
                null,
            ).toString(),
        )
    }

    private fun parseQuery(rawQuery: String?): Map<String, String> {
        require(!rawQuery.isNullOrBlank()) { "RESPECT launch parameters are missing" }
        val result = linkedMapOf<String, String>()
        rawQuery.split("&").forEach { pair ->
            val parts = pair.split("=", limit = 2)
            require(parts.size == 2) { "RESPECT launch parameter is malformed" }
            val key = decode(parts[0])
            require(key !in result) { "duplicate RESPECT launch parameter: $key" }
            result[key] = decode(parts[1])
        }
        return result
    }

    private fun required(values: Map<String, String>, key: String): String =
        values[key]?.takeIf(String::isNotBlank)
            ?: throw IllegalArgumentException("missing RESPECT launch parameter: $key")

    private fun decode(value: String): String =
        URLDecoder.decode(value, StandardCharsets.UTF_8.name())

    private fun basicAccountName(auth: String): String {
        require(auth.startsWith("Basic ")) { "launch authorization must use Basic" }
        val decoded = try {
            String(
                Base64.getDecoder().decode(auth.removePrefix("Basic ")),
                StandardCharsets.UTF_8,
            )
        } catch (error: IllegalArgumentException) {
            throw IllegalArgumentException("launch authorization is malformed", error)
        }
        val separator = decoded.indexOf(':')
        require(separator > 0 && separator < decoded.lastIndex) {
            "launch authorization is malformed"
        }
        return decoded.substring(0, separator)
    }

    private fun isHttps(value: String): Boolean =
        runCatching {
            val uri = URI(value)
            uri.scheme == "https" && !uri.host.isNullOrBlank()
        }.getOrDefault(false)
}

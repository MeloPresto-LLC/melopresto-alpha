// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import org.json.JSONArray
import org.json.JSONObject

class RespectHttpResourceTransport(
    private val connectTimeoutMs: Int = 10_000,
    private val readTimeoutMs: Int = 20_000,
    private val maxResponseBytes: Int = 50 * 1024 * 1024,
) : RespectResourceTransport {
    override fun get(url: String): RespectResourceResponse {
        var current = requireHttps(url)
        repeat(MaxRedirects + 1) { redirectCount ->
            val connection = URL(current).openConnection() as HttpURLConnection
            connection.instanceFollowRedirects = false
            connection.connectTimeout = connectTimeoutMs
            connection.readTimeout = readTimeoutMs
            connection.requestMethod = "GET"
            connection.setRequestProperty(
                "Accept",
                "application/opds+json, application/opds-publication+json, " +
                    "application/webpub+json, text/html, application/html+xml, */*;q=0.1",
            )
            val status = connection.responseCode
            if (status in RedirectStatuses) {
                require(redirectCount < MaxRedirects) {
                    "publication resource exceeded the redirect limit"
                }
                val location = connection.getHeaderField("Location")
                    ?: throw IllegalArgumentException(
                        "publication redirect did not declare a location",
                    )
                current = requireHttps(URI(current).resolve(location).toString())
                connection.disconnect()
                return@repeat
            }
            val declaredLength = connection.contentLengthLong
            require(declaredLength <= maxResponseBytes) {
                "publication response exceeds the download limit"
            }
            val stream = if (status >= 400) {
                connection.errorStream
            } else {
                connection.inputStream
            }
            val body = stream?.use { input ->
                val output = ByteArrayOutputStream(
                    minOf(
                        maxOf(declaredLength, 0L).toInt(),
                        64 * 1024,
                    ),
                )
                val buffer = ByteArray(16 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    require(output.size() + count <= maxResponseBytes) {
                        "publication response exceeds the download limit"
                    }
                    output.write(buffer, 0, count)
                }
                output.toByteArray()
            } ?: byteArrayOf()
            val result = RespectResourceResponse(
                status = status,
                mediaType = connection.contentType,
                body = body,
            )
            connection.disconnect()
            return result
        }
        error("unreachable redirect state")
    }

    private fun requireHttps(value: String): String {
        val uri = URI(value)
        require(uri.scheme == "https" && !uri.host.isNullOrBlank()) {
            "publication transport requires HTTPS"
        }
        return uri.toString()
    }

    private companion object {
        const val MaxRedirects = 5
        val RedirectStatuses = setOf(301, 302, 303, 307, 308)
    }
}

class RespectFileLessonCache(
    private val root: File,
    private val maxLessonBytes: Long = 50L * 1024L * 1024L,
    private val maxDocumentBytes: Long = 5L * 1024L * 1024L,
    private val clock: () -> Long = System::currentTimeMillis,
) : RespectLessonCache {
    private data class Entry(
        val key: String,
        val kind: String,
        val url: String,
        val integrity: String,
        val mediaType: String,
        val size: Long,
        val lastAccess: Long,
    )

    private val indexFile = root.resolve("index.json")
    private val entries = linkedMapOf<String, Entry>()

    init {
        require(maxLessonBytes > 0 && maxDocumentBytes > 0) {
            "lesson cache limits must be positive"
        }
        check(root.mkdirs() || root.isDirectory) {
            "unable to create the lesson cache"
        }
        loadIndex()
    }

    @Synchronized
    override fun read(resourceUrl: String, integrity: String): ByteArray? =
        readEntry(key("lesson", resourceUrl, integrity))

    @Synchronized
    override fun write(
        resourceUrl: String,
        integrity: String,
        mediaType: String,
        bytes: ByteArray,
    ) {
        require(bytes.size <= maxLessonBytes) {
            "lesson exceeds the bounded cache capacity"
        }
        writeEntry(
            Entry(
                key = key("lesson", resourceUrl, integrity),
                kind = "lesson",
                url = resourceUrl,
                integrity = integrity,
                mediaType = mediaType,
                size = bytes.size.toLong(),
                lastAccess = clock(),
            ),
            bytes,
        )
        evict("lesson", maxLessonBytes)
        persistIndex()
    }

    @Synchronized
    override fun remove(resourceUrl: String, integrity: String) {
        remove(key("lesson", resourceUrl, integrity))
        persistIndex()
    }

    @Synchronized
    override fun readDocument(url: String): RespectResourceResponse? {
        val entry = entries.values
            .filter { it.kind == "document" && it.url == url }
            .maxByOrNull(Entry::lastAccess)
            ?: return null
        val bytes = readEntry(entry.key) ?: return null
        return RespectResourceResponse(200, entry.mediaType, bytes)
    }

    @Synchronized
    override fun writeDocument(
        url: String,
        response: RespectResourceResponse,
    ) {
        if (response.body.size > maxDocumentBytes) return
        val mediaType = response.mediaType.orEmpty()
        val integrity = sha256(response.body)
        writeEntry(
            Entry(
                key = key("document", url, integrity),
                kind = "document",
                url = url,
                integrity = integrity,
                mediaType = mediaType,
                size = response.body.size.toLong(),
                lastAccess = clock(),
            ),
            response.body,
        )
        entries.values
            .filter {
                it.kind == "document" &&
                    it.url == url &&
                    it.key != key("document", url, integrity)
            }
            .forEach { remove(it.key) }
        evict("document", maxDocumentBytes)
        persistIndex()
    }

    private fun readEntry(key: String): ByteArray? {
        val entry = entries[key] ?: return null
        val file = root.resolve(key)
        if (!file.isFile || file.length() != entry.size) {
            remove(key)
            persistIndex()
            return null
        }
        val bytes = file.readBytes()
        entries[key] = entry.copy(lastAccess = clock())
        persistIndex()
        return bytes
    }

    private fun writeEntry(entry: Entry, bytes: ByteArray) {
        val temporary = root.resolve("${entry.key}.tmp")
        temporary.writeBytes(bytes)
        moveReplacing(temporary, root.resolve(entry.key))
        entries[entry.key] = entry
    }

    private fun evict(kind: String, maximum: Long) {
        while (entries.values.filter { it.kind == kind }.sumOf(Entry::size) > maximum) {
            val oldest = entries.values
                .filter { it.kind == kind }
                .minWithOrNull(
                    compareBy<Entry> { it.lastAccess }.thenBy { it.key },
                )
                ?: return
            remove(oldest.key)
        }
    }

    private fun remove(key: String) {
        entries.remove(key)
        root.resolve(key).delete()
    }

    private fun loadIndex() {
        if (!indexFile.isFile) return
        val values = runCatching {
            JSONArray(indexFile.readText())
        }.getOrElse { JSONArray() }
        (0 until values.length()).forEach { index ->
            runCatching {
                val value = values.getJSONObject(index)
                Entry(
                    key = value.getString("key"),
                    kind = value.getString("kind"),
                    url = value.getString("url"),
                    integrity = value.getString("integrity"),
                    mediaType = value.getString("mediaType"),
                    size = value.getLong("size"),
                    lastAccess = value.getLong("lastAccess"),
                )
            }.getOrNull()?.let { entry ->
                if (root.resolve(entry.key).isFile) {
                    entries[entry.key] = entry
                }
            }
        }
        evict("lesson", maxLessonBytes)
        evict("document", maxDocumentBytes)
        persistIndex()
    }

    private fun persistIndex() {
        val values = JSONArray()
        entries.values.sortedBy(Entry::key).forEach { entry ->
            values.put(
                JSONObject()
                    .put("key", entry.key)
                    .put("kind", entry.kind)
                    .put("url", entry.url)
                    .put("integrity", entry.integrity)
                    .put("mediaType", entry.mediaType)
                    .put("size", entry.size)
                    .put("lastAccess", entry.lastAccess),
            )
        }
        val temporary = root.resolve("index.json.tmp")
        temporary.writeText(values.toString())
        moveReplacing(temporary, indexFile)
    }

    private fun moveReplacing(source: File, destination: File) {
        runCatching {
            Files.move(
                source.toPath(),
                destination.toPath(),
                StandardCopyOption.ATOMIC_MOVE,
                StandardCopyOption.REPLACE_EXISTING,
            )
        }.getOrElse {
            Files.move(
                source.toPath(),
                destination.toPath(),
                StandardCopyOption.REPLACE_EXISTING,
            )
        }
    }

    private fun key(kind: String, url: String, integrity: String): String =
        sha256("$kind\n$url\n$integrity".encodeToByteArray())

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256")
            .digest(bytes)
            .joinToString("") { "%02x".format(it) }
}

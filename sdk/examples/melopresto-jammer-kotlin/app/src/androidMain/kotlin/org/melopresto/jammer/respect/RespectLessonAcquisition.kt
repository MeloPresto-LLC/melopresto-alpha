// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.net.URI
import java.security.MessageDigest
import java.util.Base64
import org.json.JSONArray
import org.json.JSONObject

data class RespectResourceResponse(
    val status: Int,
    val mediaType: String?,
    val body: ByteArray,
)

fun interface RespectResourceTransport {
    fun get(url: String): RespectResourceResponse
}

interface RespectLessonCache {
    fun read(resourceUrl: String, integrity: String): ByteArray?

    fun write(
        resourceUrl: String,
        integrity: String,
        mediaType: String,
        bytes: ByteArray,
    )

    fun remove(resourceUrl: String, integrity: String) = Unit

    fun readDocument(url: String): RespectResourceResponse? = null

    fun writeDocument(url: String, response: RespectResourceResponse) = Unit
}

data class RespectLessonPublication(
    val identifier: String,
    val title: String,
    val acquisitionUrl: String,
    val manifestUrl: String,
)

data class RespectAcquiredLesson(
    val publication: RespectLessonPublication,
    val resourceUrl: String,
    val mediaType: String,
    val integrity: String,
    val bytes: ByteArray,
)

class RespectLessonAcquisitionRepository(
    private val descriptorUrl: String,
    private val lessonMediaTypes: Set<String>,
    private val transport: RespectResourceTransport,
    private val cache: RespectLessonCache,
) {
    private val documents = mutableMapOf<String, RespectResourceResponse>()

    init {
        requireHttps(descriptorUrl)
        require(lessonMediaTypes.isNotEmpty()) {
            "at least one native lesson media type is required"
        }
    }

    fun discoverCatalog(): List<RespectLessonPublication> {
        val descriptor = getJsonDocument(
            descriptorUrl,
            DescriptorMediaTypes,
        )
        val catalogLink = links(descriptor)
            .singleOrNull { DefaultCatalogRelation in it.relations }
            ?: throw IllegalArgumentException(
                "CanApp descriptor must declare one default lesson catalog",
            )
        require(catalogLink.mediaType == OpdsMediaType) {
            "default lesson catalog must use the OPDS media type"
        }
        val catalogUrl = resolve(descriptorUrl, catalogLink.href)
        val catalog = getJsonDocument(catalogUrl, setOf(OpdsMediaType))
        val publications = catalog.optJSONArray("publications") ?: JSONArray()
        require(publications.length() > 0) {
            "default lesson catalog must contain publications"
        }
        return (0 until publications.length()).map { index ->
            catalogPublication(
                publications.getJSONObject(index),
                catalogUrl,
            )
        }.also { values ->
            require(values.map { it.identifier }.distinct().size == values.size) {
                "catalog publication identifiers must be unique"
            }
            require(values.map { it.acquisitionUrl }.distinct().size == values.size) {
                "catalog acquisition URLs must be unique"
            }
        }
    }

    fun acquire(publication: RespectLessonPublication): RespectAcquiredLesson =
        acquireManifest(
            manifestUrl = publication.manifestUrl,
            expectedPublicationId = publication.identifier,
            expectedAcquisitionUrl = publication.acquisitionUrl,
        )

    fun reject(acquired: RespectAcquiredLesson) {
        cache.remove(acquired.resourceUrl, acquired.integrity)
    }

    fun acquireFromLaunch(
        launchUrl: String,
        expectedPublicationId: String,
    ): RespectAcquiredLesson {
        requireHttps(launchUrl)
        val response = getDocument(
            launchUrl,
            setOf(HtmlMediaType, XhtmlMediaType),
        )
        val manifestUrl = discoverPublicationUrl(
            response.body.decodeToString(),
            launchUrl,
        )
        return acquireManifest(
            manifestUrl = manifestUrl,
            expectedPublicationId = expectedPublicationId,
            expectedAcquisitionUrl = launchUrl,
        )
    }

    private fun catalogPublication(
        value: JSONObject,
        catalogUrl: String,
    ): RespectLessonPublication {
        val metadata = value.optJSONObject("metadata")
            ?: throw IllegalArgumentException("catalog publication metadata is missing")
        val identifier = metadata.optString("identifier").takeIf(String::isNotBlank)
            ?: throw IllegalArgumentException("catalog publication identifier is missing")
        val title = localized(metadata.opt("title"))
        val acquisition = links(value)
            .singleOrNull {
                it.relations.any(OpenAccessRelations::contains)
            }
            ?: throw IllegalArgumentException(
                "catalog publication must declare one open-access acquisition link",
            )
        require(acquisition.mediaType in setOf(HtmlMediaType, XhtmlMediaType)) {
            "catalog acquisition must use an accepted HTML media type"
        }
        val manifest = resourceLinks(value)
            .singleOrNull { it.mediaType == WebPublicationMediaType }
            ?: throw IllegalArgumentException(
                "catalog publication must declare one Readium publication manifest",
            )
        return RespectLessonPublication(
            identifier = identifier,
            title = title,
            acquisitionUrl = resolve(catalogUrl, acquisition.href),
            manifestUrl = resolve(catalogUrl, manifest.href),
        )
    }

    private fun acquireManifest(
        manifestUrl: String,
        expectedPublicationId: String,
        expectedAcquisitionUrl: String,
    ): RespectAcquiredLesson {
        val manifest = getJsonDocument(
            manifestUrl,
            setOf(WebPublicationMediaType),
        )
        val metadata = manifest.optJSONObject("metadata")
            ?: throw IllegalArgumentException("publication metadata is missing")
        val identifier = metadata.optString("identifier")
        require(identifier == expectedPublicationId) {
            "publication identity does not match the selected lesson"
        }
        val readingOrder = resourceLinks(manifest, "readingOrder")
        require(
            readingOrder.any {
                sameLaunch(
                    resolve(manifestUrl, it.href),
                    expectedAcquisitionUrl,
                )
            },
        ) {
            "publication reading order does not contain the selected acquisition"
        }
        val lessonLink = resourceLinks(manifest)
            .singleOrNull { it.mediaType in lessonMediaTypes }
            ?: throw IllegalArgumentException(
                "publication must declare exactly one supported native lesson resource",
            )
        val integrity = lessonLink.integrity
            ?.takeIf(String::isNotBlank)
            ?: throw IllegalArgumentException(
                "native lesson resource must declare SHA-256 integrity",
            )
        val resourceUrl = resolve(manifestUrl, lessonLink.href)
        val cached = cache.read(resourceUrl, integrity)
        val bytes = if (cached != null && matchesIntegrity(cached, integrity)) {
            cached
        } else {
            val response = transport.get(resourceUrl)
            require(response.status == 200) {
                "native lesson resource did not return HTTP 200"
            }
            val mediaType = normalizedMediaType(response.mediaType)
            require(mediaType == lessonLink.mediaType) {
                "native lesson resource media type does not match its publication"
            }
            require(response.body.size <= MaxLessonBytes) {
                "native lesson resource exceeds the acquisition limit"
            }
            require(matchesIntegrity(response.body, integrity)) {
                "native lesson resource failed its declared integrity check"
            }
            cache.write(resourceUrl, integrity, mediaType, response.body)
            response.body
        }
        return RespectAcquiredLesson(
            publication = RespectLessonPublication(
                identifier = identifier,
                title = localized(metadata.opt("title")),
                acquisitionUrl = withoutQueryOrFragment(expectedAcquisitionUrl),
                manifestUrl = manifestUrl,
            ),
            resourceUrl = resourceUrl,
            mediaType = lessonLink.mediaType,
            integrity = integrity,
            bytes = bytes,
        )
    }

    private fun getJsonDocument(
        url: String,
        acceptedMediaTypes: Set<String>,
    ): JSONObject =
        JSONObject(getDocument(url, acceptedMediaTypes).body.decodeToString())

    private fun getDocument(
        url: String,
        acceptedMediaTypes: Set<String>,
    ): RespectResourceResponse {
        requireHttps(url)
        documents[url]?.let { return it }
        val response = runCatching { transport.get(url) }
            .getOrElse { cache.readDocument(url) ?: throw it }
        require(response.status == 200) {
            "publication resource did not return HTTP 200"
        }
        require(normalizedMediaType(response.mediaType) in acceptedMediaTypes) {
            "publication resource returned an unsupported media type"
        }
        require(response.body.size <= MaxDocumentBytes) {
            "publication document exceeds the acquisition limit"
        }
        documents[url] = response
        cache.writeDocument(url, response)
        return response
    }

    private data class Link(
        val href: String,
        val mediaType: String,
        val relations: Set<String>,
        val integrity: String?,
    )

    private fun links(value: JSONObject): List<Link> =
        resourceLinks(value, "links")

    private fun resourceLinks(
        value: JSONObject,
        key: String = "resources",
    ): List<Link> {
        val values = value.optJSONArray(key) ?: JSONArray()
        return (0 until values.length()).map { index ->
            val link = values.getJSONObject(index)
            val href = link.optString("href").takeIf(String::isNotBlank)
                ?: throw IllegalArgumentException("publication link href is missing")
            val mediaType = normalizedMediaType(link.optString("type"))
            require(mediaType.isNotBlank()) {
                "publication link media type is missing"
            }
            Link(
                href = href,
                mediaType = mediaType,
                relations = relations(link.opt("rel")),
                integrity = link.optString("integrity").takeIf(String::isNotBlank),
            )
        }
    }

    private fun localized(value: Any?): String =
        when (value) {
            is String -> value
            is JSONObject -> value.optString("en").takeIf(String::isNotBlank)
                ?: value.keys().asSequence()
                    .mapNotNull { key ->
                        value.optString(key).takeIf(String::isNotBlank)
                    }
                    .firstOrNull()
            else -> null
        }?.takeIf(String::isNotBlank)
            ?: throw IllegalArgumentException("publication title is missing")

    private fun relations(value: Any?): Set<String> =
        when (value) {
            is String -> setOf(value)
            is JSONArray -> (0 until value.length()).mapNotNull { index ->
                value.optString(index).takeIf(String::isNotBlank)
            }.toSet()
            else -> emptySet()
        }

    private fun discoverPublicationUrl(html: String, acquisitionUrl: String): String {
        val match = LinkTag.findAll(html).mapNotNull { tag ->
            val attributes = Attribute.findAll(tag.value).associate {
                it.groupValues[1].lowercase() to
                    (it.groupValues[2].ifBlank { it.groupValues[3] })
            }
            val relations = attributes["rel"]
                ?.split(Regex("\\s+"))
                .orEmpty()
            attributes["href"]?.takeIf {
                "publication" in relations &&
                    normalizedMediaType(attributes["type"]) ==
                    WebPublicationMediaType
            }
        }.singleOrNull() ?: throw IllegalArgumentException(
            "acquisition response must discover one Readium publication manifest",
        )
        return resolve(acquisitionUrl, match)
    }

    private fun resolve(base: String, reference: String): String =
        URI(base).resolve(reference).toString().also(::requireHttps)

    private fun sameLaunch(first: String, second: String): Boolean =
        withoutQueryOrFragment(first) == withoutQueryOrFragment(second)

    private fun withoutQueryOrFragment(value: String): String {
        val uri = URI(value)
        return URI(
            uri.scheme,
            uri.authority,
            uri.path,
            null,
            null,
        ).toString()
    }

    private fun matchesIntegrity(bytes: ByteArray, integrity: String): Boolean {
        require(integrity.startsWith(Sha256Prefix)) {
            "native lesson integrity must use SHA-256"
        }
        val expected = runCatching {
            Base64.getDecoder().decode(integrity.removePrefix(Sha256Prefix))
        }.getOrElse {
            throw IllegalArgumentException("native lesson integrity is malformed", it)
        }
        val actual = MessageDigest.getInstance("SHA-256").digest(bytes)
        return MessageDigest.isEqual(actual, expected)
    }

    private fun requireHttps(value: String) {
        val uri = runCatching { URI(value) }.getOrNull()
        require(uri?.scheme == "https" && !uri.host.isNullOrBlank()) {
            "publication acquisition requires HTTPS"
        }
    }

    private fun normalizedMediaType(value: String?): String =
        value.orEmpty().substringBefore(";").trim().lowercase()

    private companion object {
        const val DefaultCatalogRelation =
            "https://respect.ustadmobile.com/ns/default-lesson-catalog"
        const val OpdsMediaType = "application/opds+json"
        const val WebPublicationMediaType = "application/webpub+json"
        const val HtmlMediaType = "text/html"
        const val XhtmlMediaType = "application/html+xml"
        const val Sha256Prefix = "sha256-"
        const val MaxDocumentBytes = 2 * 1024 * 1024
        const val MaxLessonBytes = 50 * 1024 * 1024
        val DescriptorMediaTypes = setOf(
            "application/opds-publication+json",
            OpdsMediaType,
        )
        val OpenAccessRelations = setOf(
            "http://opds-spec.org/acquisition/open-access",
            "http://opds-spec.org/acquisition",
        )
        val LinkTag = Regex("<link\\b[^>]*>", RegexOption.IGNORE_CASE)
        val Attribute = Regex(
            """([A-Za-z_:][-A-Za-z0-9_:.]*)\s*=\s*(?:\"([^\"]*)\"|'([^']*)')""",
        )
    }
}

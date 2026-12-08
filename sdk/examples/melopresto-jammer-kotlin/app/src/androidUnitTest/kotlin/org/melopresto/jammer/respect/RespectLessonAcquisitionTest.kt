// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer.respect

import java.security.MessageDigest
import java.nio.file.Files
import java.util.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import org.json.JSONArray
import org.json.JSONObject

class RespectLessonAcquisitionTest {
    @Test
    fun discoveryLoadsOnlyDescriptorAndCatalogMetadata() {
        val fixture = Fixture()

        val lessons = fixture.repository.discoverCatalog()

        assertEquals(listOf("Lesson One", "Lesson Two"), lessons.map { it.title })
        assertEquals(
            listOf(fixture.descriptorUrl, fixture.catalogUrl),
            fixture.transport.requestedUrls,
        )
        assertTrue(fixture.resourceOneUrl !in fixture.transport.requestedUrls)
        assertTrue(fixture.resourceTwoUrl !in fixture.transport.requestedUrls)
    }

    @Test
    fun selectionAcquiresExactlyOneManifestAndLessonThenReusesTheCache() {
        val fixture = Fixture()
        val selected = fixture.repository.discoverCatalog().first()

        val first = fixture.repository.acquire(selected)
        val second = fixture.repository.acquire(selected)

        assertEquals("lesson-one", first.publication.identifier)
        assertEquals(fixture.lessonOne.decodeToString(), first.bytes.decodeToString())
        assertEquals(first.publication, second.publication)
        assertTrue(first.bytes.contentEquals(second.bytes))
        assertEquals(1, fixture.transport.requestedUrls.count { it == fixture.manifestOneUrl })
        assertEquals(1, fixture.transport.requestedUrls.count { it == fixture.resourceOneUrl })
        assertTrue(fixture.manifestTwoUrl !in fixture.transport.requestedUrls)
        assertTrue(fixture.resourceTwoUrl !in fixture.transport.requestedUrls)
    }

    @Test
    fun acquisitionLaunchDiscoversItsReadiumManifestAndExactPublication() {
        val fixture = Fixture()

        val acquired = fixture.repository.acquireFromLaunch(
            fixture.launchOneUrl + "?endpoint=ignored",
            expectedPublicationId = "lesson-one",
        )

        assertEquals("lesson-one", acquired.publication.identifier)
        assertEquals(
            listOf(fixture.launchOneUrl + "?endpoint=ignored", fixture.manifestOneUrl, fixture.resourceOneUrl),
            fixture.transport.requestedUrls,
        )
    }

    @Test
    fun acquisitionRejectsWrongMediaTypeIdentityAndIntegrity() {
        val wrongType = Fixture(resourceOneType = "text/plain")
        val selected = wrongType.repository.discoverCatalog().first()
        assertFailsWith<IllegalArgumentException> {
            wrongType.repository.acquire(selected)
        }

        val wrongIdentity = Fixture(manifestOneId = "another-lesson")
        val identitySelection = wrongIdentity.repository.discoverCatalog().first()
        assertFailsWith<IllegalArgumentException> {
            wrongIdentity.repository.acquire(identitySelection)
        }

        val wrongIntegrity = Fixture(integrityOne = integrity("different".encodeToByteArray()))
        val integritySelection = wrongIntegrity.repository.discoverCatalog().first()
        assertFailsWith<IllegalArgumentException> {
            wrongIntegrity.repository.acquire(integritySelection)
        }
    }

    @Test
    fun fileCachePersistsDocumentsAndEvictsLeastRecentlyUsedLessonBytes() {
        val root = Files.createTempDirectory("melopresto-jammer-lesson-cache").toFile()
        var tick = 0L
        val cache = RespectFileLessonCache(
            root,
            maxLessonBytes = 10,
            clock = { ++tick },
        )
        val first = "first!".encodeToByteArray()
        val second = "second".encodeToByteArray()
        val firstIntegrity = integrity(first)
        val secondIntegrity = integrity(second)
        val document = RespectResourceResponse(
            200,
            OpdsMediaType,
            """{"metadata":{"title":"Cached"}}""".encodeToByteArray(),
        )

        cache.writeDocument("https://lessons.example/catalog.json", document)
        cache.write("https://lessons.example/first", firstIntegrity, LessonMediaType, first)
        assertTrue(
            cache.read("https://lessons.example/first", firstIntegrity)
                ?.contentEquals(first) == true,
        )
        cache.write("https://lessons.example/second", secondIntegrity, LessonMediaType, second)

        assertEquals(
            document.body.decodeToString(),
            cache.readDocument("https://lessons.example/catalog.json")
                ?.body
                ?.decodeToString(),
        )
        assertEquals(null, cache.read("https://lessons.example/first", firstIntegrity))
        assertTrue(
            cache.read("https://lessons.example/second", secondIntegrity)
                ?.contentEquals(second) == true,
        )
    }

    private class Fixture(
        resourceOneType: String = LessonMediaType,
        manifestOneId: String = "lesson-one",
        integrityOne: String? = null,
    ) {
        val descriptorUrl = "https://lessons.example/melopresto-jammer/descriptor.json"
        val catalogUrl = "https://lessons.example/melopresto-jammer/catalog.json"
        val launchOneUrl = "https://lessons.example/melopresto-jammer/launch/lesson-one"
        val launchTwoUrl = "https://lessons.example/melopresto-jammer/launch/lesson-two"
        val manifestOneUrl = "https://lessons.example/melopresto-jammer/lessons/lesson-one/publication.json"
        val manifestTwoUrl = "https://lessons.example/melopresto-jammer/lessons/lesson-two/publication.json"
        val resourceOneUrl = "https://lessons.example/melopresto-jammer/lessons/lesson-one/one.lesson"
        val resourceTwoUrl = "https://lessons.example/melopresto-jammer/lessons/lesson-two/two.lesson"
        val lessonOne = """{"title":"Lesson One"}""".encodeToByteArray()
        val lessonTwo = """{"title":"Lesson Two"}""".encodeToByteArray()
        val transport = FakeResourceTransport()
        val repository: RespectLessonAcquisitionRepository

        init {
            val actualIntegrityOne = integrityOne ?: integrity(lessonOne)
            transport.responses[descriptorUrl] = jsonResponse(
                JSONObject()
                    .put("metadata", JSONObject().put("identifier", "canapp"))
                    .put(
                        "links",
                        JSONArray().put(
                            JSONObject()
                                .put("rel", JSONArray().put(DefaultCatalogRelation))
                                .put("href", "catalog.json")
                                .put("type", OpdsMediaType),
                        ),
                    ),
            )
            transport.responses[catalogUrl] = jsonResponse(
                JSONObject()
                    .put("metadata", JSONObject().put("title", "Lessons"))
                    .put(
                        "publications",
                        JSONArray()
                            .put(
                                catalogPublication(
                                    "lesson-one",
                                    "Lesson One",
                                    "launch/lesson-one",
                                    "lessons/lesson-one/publication.json",
                                ),
                            )
                            .put(
                                catalogPublication(
                                    "lesson-two",
                                    "Lesson Two",
                                    "launch/lesson-two",
                                    "lessons/lesson-two/publication.json",
                                ),
                            ),
                    ),
            )
            transport.responses[launchOneUrl + "?endpoint=ignored"] =
                RespectResourceResponse(
                    200,
                    "text/html",
                    """<html><head><link rel="publication" type="$WebPublicationMediaType" href="../lessons/lesson-one/publication.json"></head></html>"""
                        .encodeToByteArray(),
                )
            transport.responses[manifestOneUrl] = jsonResponse(
                publicationManifest(
                    manifestOneId,
                    "Lesson One",
                    "../../launch/lesson-one",
                    "one.lesson",
                    actualIntegrityOne,
                ),
                WebPublicationMediaType,
            )
            transport.responses[manifestTwoUrl] = jsonResponse(
                publicationManifest(
                    "lesson-two",
                    "Lesson Two",
                    "../../launch/lesson-two",
                    "two.lesson",
                    integrity(lessonTwo),
                ),
                WebPublicationMediaType,
            )
            transport.responses[resourceOneUrl] =
                RespectResourceResponse(200, resourceOneType, lessonOne)
            transport.responses[resourceTwoUrl] =
                RespectResourceResponse(200, LessonMediaType, lessonTwo)
            repository = RespectLessonAcquisitionRepository(
                descriptorUrl = descriptorUrl,
                lessonMediaTypes = setOf(LessonMediaType),
                transport = transport,
                cache = InMemoryLessonCache(),
            )
        }

        private fun catalogPublication(
            identifier: String,
            title: String,
            launchHref: String,
            manifestHref: String,
        ): JSONObject =
            JSONObject()
                .put(
                    "metadata",
                    JSONObject()
                        .put("identifier", identifier)
                        .put("title", JSONObject().put("en", title)),
                )
                .put(
                    "links",
                    JSONArray().put(
                        JSONObject()
                            .put("rel", JSONArray().put(OpenAccessRelation))
                            .put("href", launchHref)
                            .put("type", "text/html"),
                    ),
                )
                .put(
                    "resources",
                    JSONArray().put(
                        JSONObject()
                            .put("href", manifestHref)
                            .put("type", WebPublicationMediaType),
                    ),
                )

        private fun publicationManifest(
            identifier: String,
            title: String,
            launchHref: String,
            resourceHref: String,
            resourceIntegrity: String,
        ): JSONObject =
            JSONObject()
                .put(
                    "metadata",
                    JSONObject()
                        .put("identifier", identifier)
                        .put("title", JSONObject().put("en", title)),
                )
                .put(
                    "readingOrder",
                    JSONArray().put(
                        JSONObject()
                            .put("href", launchHref)
                            .put("type", "text/html"),
                    ),
                )
                .put(
                    "resources",
                    JSONArray().put(
                        JSONObject()
                            .put("href", resourceHref)
                            .put("type", LessonMediaType)
                            .put("integrity", resourceIntegrity),
                    ),
                )

        private fun jsonResponse(
            value: JSONObject,
            mediaType: String = OpdsMediaType,
        ) = RespectResourceResponse(
            200,
            mediaType,
            value.toString().encodeToByteArray(),
        )
    }

    private class FakeResourceTransport : RespectResourceTransport {
        val responses = linkedMapOf<String, RespectResourceResponse>()
        val requestedUrls = mutableListOf<String>()

        override fun get(url: String): RespectResourceResponse {
            requestedUrls += url
            return responses[url] ?: error("unexpected resource request: $url")
        }
    }

    private class InMemoryLessonCache : RespectLessonCache {
        private val values = mutableMapOf<String, ByteArray>()

        override fun read(resourceUrl: String, integrity: String): ByteArray? =
            values["$resourceUrl\n$integrity"]

        override fun write(
            resourceUrl: String,
            integrity: String,
            mediaType: String,
            bytes: ByteArray,
        ) {
            values["$resourceUrl\n$integrity"] = bytes.copyOf()
        }
    }

    companion object {
        private const val DefaultCatalogRelation =
            "https://respect.ustadmobile.com/ns/default-lesson-catalog"
        private const val OpenAccessRelation =
            "http://opds-spec.org/acquisition/open-access"
        private const val OpdsMediaType = "application/opds+json"
        private const val WebPublicationMediaType = "application/webpub+json"
        private const val LessonMediaType = "application/vnd.example.lesson+json"

        private fun integrity(bytes: ByteArray): String =
            "sha256-" + Base64.getEncoder().encodeToString(
                MessageDigest.getInstance("SHA-256").digest(bytes),
            )
    }
}

// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer.lesson

import java.io.File

internal fun checkedInLessonFixtures(): File {
    val workingDirectory = File(checkNotNull(System.getProperty("user.dir"))).canonicalFile
    val alphaRoot = generateSequence(workingDirectory) { it.parentFile }.firstOrNull { candidate ->
        candidate.resolve("Libraries/melo/Cargo.toml").isFile ||
            candidate.resolve(".git").exists()
    } ?: error("Could not find the checkout containing the Android tests: $workingDirectory")
    val fixtures = alphaRoot.resolve("sdk/examples/melopresto-jammer-kotlin/fixtures/lesson-tests")
    check(fixtures.isDirectory) { "Checked-in lesson fixtures missing at $fixtures" }
    return fixtures
}

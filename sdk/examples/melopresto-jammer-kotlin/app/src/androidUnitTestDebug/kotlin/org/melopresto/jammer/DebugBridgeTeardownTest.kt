// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import org.json.JSONObject
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

/**
 * Regression lock for the debug-bridge use-after-free: once the engine is
 * destroyed (native handle zeroed), every path the MeloSim bridge worker thread
 * can take must short-circuit before reaching a native call, reporting
 * BAD_HANDLE instead of dereferencing freed memory. These run on the host JVM
 * with no native library loaded, so any test reaching a native call fails loudly
 * with UnsatisfiedLinkError.
 */
class DebugBridgeTeardownTest {
    @Test
    fun destroyedEngineShortCircuitsAllNativeEntryPoints() {
        val engine = JammerAudioEngine.inertForTest()
        assertFalse(engine.start())
        engine.stop()
        engine.allOff()
        engine.destroy()
        assertFalse(engine.transposeReferenceByLatticeInterval(ShiftTransposeDelta(nPer = 0, nGen = 1)))
        engine.noteOn2032(50, 0.9f)
        engine.noteOff2032(50)
        engine.setShiftActive(true)
        engine.lessonClick(accent = true)
        assertEquals(false, engine.blueAxisConsonanceCue())
    }

    @Test
    fun destroyedEngineNeverInvokesWithNativeHandleBlock() {
        val engine = JammerAudioEngine.inertForTest()
        var called = false
        val result = engine.withNativeHandle {
            called = true
            it
        }
        assertNull(result)
        assertFalse(called)
    }

    @Test
    fun bridgeCallsOnDestroyedEngineReportBadHandle() {
        val native = MeloSimDebugBridgeNative(JammerAudioEngine.inertForTest())
        assertEquals(BridgeStatusCode.BAD_HANDLE.code, native.setParamF32("tuning.generator_cents", 700.25f))
        assertEquals(BridgeStatusCode.BAD_HANDLE.code, native.setParamBool("motion.axis.vibrato.active", true))
        assertEquals(BridgeStatusCode.BAD_HANDLE.code, native.lessonClick(accent = true))
        assertEquals(
            BridgeStatusCode.BAD_HANDLE.code,
            native.setTuningSnapshot("tuning", "meantone", 696.6f, 1200f, 261.6f, 5f, 0f, 0f),
        )
        assertEquals("{}", native.snapshotJson())
    }

    @Test
    fun bridgeMessageOnDestroyedEngineRoutesToBadHandleError() {
        val router = MeloSimBridgeRouter(MeloSimDebugBridgeNative(JammerAudioEngine.inertForTest()))
        val response = JSONObject(
            router.route(
                """{"type":"set_param_f32","protocol":"$MeloSimBridgeProtocol","seq":3,"id":"tuning.generator_cents","value":700.25}""",
            ),
        )
        assertEquals("error", response.getString("type"))
        assertEquals("BAD_HANDLE", response.getString("code"))
        assertEquals("native audio handle is unavailable", response.getString("message"))
    }

    @Test
    fun stoppingBridgeWithoutStartIsSafeNoOp() {
        stopJammerDebugBridge()
        stopJammerDebugBridge()
    }
}

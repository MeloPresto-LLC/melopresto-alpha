// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.os.Process
import android.util.Log
import java.io.File
import java.util.concurrent.locks.LockSupport
import org.json.JSONObject
import org.melopresto.jammer.uniffi.dtf0NoteForPeriodGenerator

private const val LatencySeriesLogTag = "JammerLatencySeries"

/** One note event of a series, [atNs] after the series starts. */
internal data class LatencySeriesEvent(val atNs: Long, val note: Int, val on: Boolean)

/**
 * The note events of a series in time order: [count] notes, one every
 * [periodNs], each held [holdNs], cycling through [notes]. At one moment a
 * release comes before a start.
 */
internal fun latencySeriesSchedule(notes: List<Int>, count: Int, periodNs: Long, holdNs: Long): List<LatencySeriesEvent> {
    require(notes.isNotEmpty() && count >= 0 && periodNs > 0 && holdNs > 0)
    val events = ArrayList<LatencySeriesEvent>(2 * count)
    for (index in 0 until count) {
        val note = notes[index % notes.size]
        events += LatencySeriesEvent(index * periodNs, note, on = true)
        events += LatencySeriesEvent(index * periodNs + holdNs, note, on = false)
    }
    return events.sortedWith(compareBy<LatencySeriesEvent> { it.atNs }.thenBy { it.on })
}

/**
 * Debug builds only: plays a timed series of notes into the engine, the way
 * the button-field's touch handler does, through [JammerAudioEngine.noteOn2032]
 * and [JammerAudioEngine.noteOff2032]. Each event is stamped with the clock
 * as that call is made: the first line of MeloPresto Jammer's code that
 * handles a note, the touch event's own time being out of reach of a
 * scripted series. The notes are named by their lattice points, and the
 * Kernel gives each its note number. What was played is written to
 * `<name>.series` beside the latency tap's files: per event, `on` or `off`,
 * the note, the planned time and the stamp.
 *
 * The specification: `{"name", "points": [[nPer, nGen], …], "count",
 * "period_ms", "hold_ms", "velocity"}`.
 */
internal object LatencySeriesPlayer {
    @Volatile private var playing: Thread? = null

    fun start(engine: JammerAudioEngine, spec: JSONObject, folder: File): String? = synchronized(this) {
        if (playing?.isAlive == true) return "a series already plays"
        val name = spec.optString("name")
        if (!name.matches(Regex("[A-Za-z0-9_-]{1,64}"))) return "a series name is 1 to 64 letters, digits, '-' or '_'"
        val points = spec.optJSONArray("points") ?: return "no points"
        val notes = (0 until points.length()).map { index ->
            val point = points.getJSONArray(index)
            dtf0NoteForPeriodGenerator(point.getInt(0), point.getInt(1))?.toInt()
                ?: return "the lattice point ${point} has no note number"
        }
        if (notes.isEmpty()) return "no points"
        val count = spec.optInt("count", 0)
        val periodNs = (spec.optDouble("period_ms", 0.0) * 1e6).toLong()
        val holdNs = (spec.optDouble("hold_ms", 0.0) * 1e6).toLong()
        val velocity = spec.optDouble("velocity", 0.9).toFloat()
        if (count < 1 || periodNs <= 0 || holdNs <= 0) return "count, period_ms and hold_ms must be positive"
        val events = latencySeriesSchedule(notes, count, periodNs, holdNs)
        val thread = Thread({ play(engine, events, velocity, File(folder, "$name.series")) }, "melo-latency-series")
        thread.isDaemon = true
        playing = thread
        thread.start()
        null
    }

    private fun play(engine: JammerAudioEngine, events: List<LatencySeriesEvent>, velocity: Float, file: File) {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO) }
        val lines = StringBuilder(events.size * 40)
        val origin = System.nanoTime() + StartLeadNs
        for (event in events) {
            val due = origin + event.atNs
            while (true) {
                val left = due - System.nanoTime()
                if (left <= 0) break
                LockSupport.parkNanos(left)
            }
            val stamp = System.nanoTime()
            if (event.on) engine.noteOn2032(event.note, velocity, stamp) else engine.noteOff2032(event.note, stamp)
            lines.append(if (event.on) "on " else "off ").append(event.note).append(' ').append(due).append(' ').append(stamp).append('\n')
        }
        runCatching { file.writeText(lines.toString()) }.onFailure { Log.w(LatencySeriesLogTag, "the series was not written", it) }
        Log.i(LatencySeriesLogTag, "series ${file.name} done: ${events.size} events")
    }

    /** The series starts this long after it is asked for, so that the first event is on time. */
    private const val StartLeadNs = 200_000_000L
}

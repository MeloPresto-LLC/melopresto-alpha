// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

package org.melopresto.jammer

import android.util.Log
import android.view.ViewGroup
import android.view.ViewTreeObserver

/**
 * A debug build checks, before every frame is drawn, that the view showing the synthesizer's screen does not reach
 * past the panel that holds it (log tag `JammerSynthFrame`): each frame in which it does is logged, and every change
 * of the panel's size is logged with the count of frames checked. A release build has no such check.
 */
internal fun debugWatchSynthScreenFrame(frame: ViewGroup) {
    var frames = 0
    var past = 0
    var lastPanel = ""
    frame.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
        override fun onPreDraw(): Boolean {
            frames++
            val panel = "${frame.width}x${frame.height}"
            for (index in 0 until frame.childCount) {
                val child = frame.getChildAt(index)
                val right = child.left + child.width * child.scaleX
                val bottom = child.top + child.height * child.scaleY
                if (right > frame.width + 0.5f || bottom > frame.height + 0.5f) {
                    past++
                    Log.w("JammerSynthFrame", "frame $frames: the screen reaches ${right}x$bottom past its $panel panel")
                }
            }
            if (panel != lastPanel) {
                Log.i("JammerSynthFrame", "panel $panel after $frames frames checked, $past past the panel")
                lastPanel = panel
            }
            return true
        }
    })
}

// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import UIKit
import MeloPrestoJammerShared

/// Forward the original UIKit events before the next drawing frame. The shared
/// field owns note lifetimes, SHIFT and the mapping from field fractions to pixels.
final class JammerFieldTouches: UIGestureRecognizer {
    private let input: JammerFieldInput
    private var down = Set<Int64>()
    #if DEBUG
    weak var capture: MeloPrestoAudioCapture?
    #endif

    init(input: JammerFieldInput) {
        self.input = input
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
    }

    private func id(_ touch: UITouch) -> Int64 {
        Int64(Int(bitPattern: Unmanaged.passUnretained(touch).toOpaque()))
    }

    private func forward(_ touches: Set<UITouch>, began: Bool) {
        guard let view, view.bounds.width > 0, view.bounds.height > 0 else { return }
        for touch in touches {
            let key = id(touch)
            let point = touch.location(in: view)
            let x = (point.x - view.bounds.minX) / view.bounds.width
            let y = (point.y - view.bounds.minY) / view.bounds.height
            if began {
                #if DEBUG
                if let capture {
                    capture.mark("delivered", ns: Int64(ProcessInfo.processInfo.systemUptime * 1_000_000_000))
                    capture.mark("uikit_on", ns: Int64(touch.timestamp * 1_000_000_000))
                }
                #endif
                down.insert(key)
                input.beginTouch(id: key, x: x, y: y)
            } else if down.contains(key) {
                input.moveTouch(id: key, x: x, y: y)
            }
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) { forward(touches, began: true) }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) { forward(touches, began: false) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        for touch in touches {
            if let key = down.remove(id(touch)) { input.endTouch(id: key) }
        }
        if down.isEmpty { state = .failed }
    }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        touchesEnded(touches, with: event)
    }
    override func reset() {
        super.reset()
        let remaining = down
        down.removeAll()
        for key in remaining { input.endTouch(id: key) }
    }
    override func canPrevent(_ other: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }
}

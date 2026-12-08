// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import MeloPrestoJammerShared
import UIKit

/// Prepare the lettering once. The shared controller can then show or hide it in
/// the button callback, without waiting for Compose to redraw the instrument.
@MainActor
final class JammerShiftLayer: UIImageView {
    func install(over field: UIView, in container: UIView) {
        let style = JammerShiftIndicator.shared
        let ink = UInt32(bitPattern: style.inkArgb)
        let color = UIColor(red: CGFloat((ink >> 16) & 255) / 255,
                            green: CGFloat((ink >> 8) & 255) / 255,
                            blue: CGFloat(ink & 255) / 255, alpha: 1)
        let font = UIFont.boldSystemFont(ofSize: CGFloat(style.size))
        let text = NSAttributedString(string: style.text, attributes: [.font: font, .foregroundColor: color])
        let size = text.size()
        image = UIGraphicsImageRenderer(size: CGSize(width: ceil(size.width), height: ceil(size.height))).image { _ in
            text.draw(at: .zero)
        }
        isHidden = true
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(self)
        let inset = CGFloat(style.insetPx) / field.traitCollection.displayScale
        NSLayoutConstraint.activate([
            leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: inset),
            topAnchor.constraint(equalTo: field.topAnchor, constant: inset + font.pointSize - font.ascender),
        ])
    }
}

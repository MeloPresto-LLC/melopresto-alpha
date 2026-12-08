// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import AVFAudio
import MediaPlayer
import MeloPrestoJammerShared
import UIKit

/// Keep the system volume panel from taking the next button event away from the field.
/// Only native button phases determine SHIFT. Volume observations correct system gain.
@MainActor
final class JammerPlayVolume {
    private var control: MPVolumeView?
    private let audio = AVAudioSession.sharedInstance()
    private var observation: NSKeyValueObservation?
    private var routeObserver: NSObjectProtocol?
    // Ti₀ removes the shared field before the player lets go. Remember which
    // physical releases still belong to that gesture, even on Jammer Home.
    private var outstanding = Set<ShiftRockerKey>()
    var held: Bool { !outstanding.isEmpty }
    var settling: Bool { ProcessInfo.processInfo.systemUptime < restoreUntil }
    private var savedLevel: Float?
    private var restoreUntil: TimeInterval = 0

    func attach(to view: UIView) {
        guard control == nil else { return }
        let control = MPVolumeView(frame: CGRect(x: 0, y: 0, width: 160, height: 44))
        self.control = control
        control.showsRouteButton = false
        control.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        control.isUserInteractionEnabled = false
        control.accessibilityElementsHidden = true
        view.insertSubview(control, at: 0)
        observation = audio.observe(\.outputVolume) { [weak self] _, _ in
            DispatchQueue.main.async { self?.restoreButtonChange() }
        }
        routeObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification, object: audio, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.savedLevel = nil }
        }
    }

    /// A foreground system interruption can cancel the button before iOS stops
    /// repeating its volume steps. Keep the original level briefly on this route.
    func interrupted() {
        let now = ProcessInfo.processInfo.systemUptime
        let wasHeld = held
        outstanding.removeAll()
        guard savedLevel != nil, wasHeld || now <= restoreUntil else { return }
        restoreUntil = now + 1
        restoreButtonChange()
    }

    func detach(restore: Bool = true) {
        if restore { restoreButtonChange() }
        if let routeObserver { NotificationCenter.default.removeObserver(routeObserver) }
        routeObserver = nil
        observation = nil
        outstanding.removeAll()
        savedLevel = nil
        restoreUntil = 0
        control?.removeFromSuperview()
        control = nil
    }

    func button(_ key: ShiftRockerKey, pressed: Bool) {
        if pressed {
            guard outstanding.insert(key).inserted, outstanding.count == 1 else { return }
            if savedLevel == nil || ProcessInfo.processInfo.systemUptime > restoreUntil {
                savedLevel = audio.outputVolume
            }
        } else {
            guard outstanding.remove(key) != nil, !held else { return }
            // iOS can deliver the volume step after dispatching a short tap's release.
            restoreUntil = ProcessInfo.processInfo.systemUptime + 0.2
            restoreButtonChange()
        }
    }

    private func restoreButtonChange(retry: Int = 0) {
        guard held || ProcessInfo.processInfo.systemUptime <= restoreUntil,
              let savedLevel, abs(audio.outputVolume - savedLevel) > 0.0001,
              let slider = control?.subviews.compactMap({ $0 as? UISlider }).first else { return }
        slider.setValue(savedLevel, animated: false)
        slider.sendActions(for: .valueChanged)
        slider.sendActions(for: .touchUpInside)
        // The system slider may receive its own update after the audio-session observer.
        // Check the actual level again once the slider has caught up.
        if retry < 3 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.015) { [weak self] in
                self?.restoreButtonChange(retry: retry + 1)
            }
        }
    }
}

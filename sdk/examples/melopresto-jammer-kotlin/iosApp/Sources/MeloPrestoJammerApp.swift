// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import SwiftUI
import MeloPrestoJammerShared
import AVFAudio

@main
struct MeloPrestoJammerApp: App {
    var body: some Scene {
        WindowGroup {
            JammerRootView().background(Color.black).statusBarHidden(true)
        }
    }
}

private struct JammerRootView: UIViewControllerRepresentable {
    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var sound = MeloPrestoSoundCoordinator()

    func makeUIViewController(context: Context) -> UIViewController {
        guard let url = Bundle.main.url(forResource: "melo_sound_library", withExtension: "json"),
              let library = try? String(contentsOf: url, encoding: .utf8),
              let profileURL = Bundle.main.url(forResource: "receiver-profiles", withExtension: "json"),
              let profiles = try? String(contentsOf: profileURL, encoding: .utf8) else {
            return UIHostingController(rootView: Text("The MeloPresto Sound library is missing from this build."))
        }
        sound.configure(libraryJson: library, profilesJson: profiles)
        context.coordinator.sound = sound
        #if DEBUG
        let startInFreePlay = ProcessInfo.processInfo.environment["MELO_IOS_FIELD_PROBE"] == "1"
        #else
        let startInFreePlay = false
        #endif
        let field = JammerIosLauncherKt.JammerIosViewController(
            noteSink: sound,
            midiState: sound.midiState,
            midiBridge: sound,
            synthState: sound.synthState,
            synthBridge: sound,
            fieldInput: context.coordinator.fieldInput,
            onExit: context.coordinator.exitToHome,
            startInFreePlay: startInFreePlay
        )
        let container = JammerEditorContainer(field: field, input: context.coordinator.fieldInput)
        context.coordinator.container = container
        sound.onShiftChanged = { [weak container] active in
            container?.showShift(active)
            #if DEBUG
            container?.volumeProbe?.shift = active
            #endif
        }
        #if DEBUG
        if sound.parityCapture?.measuresTouch == true { container.touches.capture = sound.parityCapture }
        if ProcessInfo.processInfo.environment["MELO_IOS_TOUCH_SOUND_PROBE"] == "1" {
            container.updateTouchSoundProbe(sound.touchSoundProbeState ?? "waiting")
            sound.onTouchSoundProbeUpdate = { [weak container] phase in
                container?.updateTouchSoundProbe(phase)
            }
        }
        #endif
        container.setPlayMode(sound.isPlayModeActive)
        sound.onPlayModeChanged = { [weak container] active in container?.setPlayMode(active) }
        sound.showSynthesizerEditor = { [weak container] editor, title in
            container?.show(editor: editor, title: title)
        }
        sound.hideSynthesizerEditor = { [weak container] in container?.hideEditor() }
        container.onReturn = { [weak sound] in sound?.closeSynthesizerScreen() }
        return container
    }

    func updateUIViewController(_ uiViewController: UIViewController, context: Context) {
        if scenePhase == .background { context.coordinator.exitInstructions?.dismiss(animated: false) }
        let active = scenePhase == .active
        #if DEBUG
        (uiViewController as? JammerEditorContainer)?.volumeProbe?.mark("scene \(scenePhase)")
        #endif
        context.coordinator.fieldInput.setSceneActive(active: active)
        (uiViewController as? JammerEditorContainer)?.setScenePhase(scenePhase)
        if active { sound.resume() }
        else { sound.suspend() }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    static func dismantleUIViewController(_ uiViewController: UIViewController, coordinator: Coordinator) {
        (uiViewController as? JammerEditorContainer)?.setScenePhase(.background)
        coordinator.sound?.close()
        coordinator.sound = nil
    }

    @MainActor
    final class Coordinator {
        let fieldInput = JammerFieldInput()
        var sound: MeloPrestoSoundCoordinator?
        weak var container: UIViewController?
        weak var exitInstructions: UIAlertController?

        func exitToHome() {
            guard let container, let scene = container.view.window?.windowScene else { return }
            let application = UIApplication.shared
            if UIAccessibility.isGuidedAccessEnabled {
                showExitInstructions("End Guided Access on this iPhone, then tap Exit again.", in: container)
                return
            }
            if application.supportsMultipleScenes {
                application.requestSceneSessionDestruction(scene.session, options: nil) { [weak self, weak container] _ in
                    if let container { self?.leaveSingleWindow(in: container) }
                }
            } else {
                leaveSingleWindow(in: container)
            }
        }

        private func leaveSingleWindow(in container: UIViewController) {
            #if DEBUG
            // The privately installed iPhone build can ask SpringBoard to background the app.
            // Exclude this non-public selector from distribution builds.
            let application = UIApplication.shared
            let suspend = NSSelectorFromString("suspend")
            if application.responds(to: suspend) {
                application.perform(suspend)
                return
            }
            #endif
            showExitInstructions("Swipe up from the bottom edge and lift your finger to return to the iPhone Home Screen. If your iPhone has a Home button, press it.", in: container)
        }

        private func showExitInstructions(_ message: String, in container: UIViewController) {
            let alert = UIAlertController(title: "Exit Jammer", message: message, preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
            exitInstructions = alert
            container.present(alert, animated: true)
        }
    }
}

/// Keeps the selected instrument's native editor above the same live Compose field.
/// Child containment preserves extension touch handling without presenting a modal.
@MainActor
private final class JammerEditorContainer: UIViewController {
    private let field: UIViewController
    // A sibling above the playable field bypasses Compose's gesture arbitration.
    // Keep the underlying field available to accessibility and native editors.
    private let surface = UIView()
    let touches: JammerFieldTouches
    private let stack = UIStackView()
    private let editorPanel = UIStackView()
    private var editor: UIViewController?
    private var editorHeight: NSLayoutConstraint?
    private var playMode = false
    #if DEBUG
    private var touchSoundProbe: UILabel?
    let volumeProbe = JammerVolumeProbe.makeIfRequested()
    #endif
    private var scenePhase: ScenePhase = .background
    private var sceneActive: Bool { scenePhase == .active }
    private let input: JammerFieldInput
    private let playVolume = JammerPlayVolume()
    private let shiftIndicator = JammerShiftLayer()

    func showShift(_ active: Bool) {
        let visible = active && playMode && sceneActive
        let hidden = !visible
        guard shiftIndicator.isHidden != hidden else { return }
        shiftIndicator.isHidden = hidden
        #if DEBUG
        volumeProbe?.markDisplay(visible)
        #endif
    }

    private lazy var volumeButtons = JammerVolumeButtons { [weak self] up, pressed, cancelled, timestamp in
        guard let self, self.sceneActive else { return }
        #if DEBUG
        self.volumeProbe?.mark("native time=\(timestamp) up=\(up) pressed=\(pressed) cancelled=\(cancelled)")
        #endif
        self.handleVolumeButton(up: up, pressed: pressed, cancelled: cancelled)
    }

    private func handleVolumeButton(up: Bool, pressed: Bool, cancelled: Bool) {
        if !playMode && !playVolume.held {
            // A new Home press during the late-step window is an ordinary volume adjustment.
            playVolume.detach(restore: false)
            volumeButtons.detach()
            return
        }
        let key: ShiftRockerKey = up ? .volumeup : .volumedown
        playVolume.button(key, pressed: pressed)
        if playMode {
            if cancelled { input.cancelVolumeButton(key: key) }
            else { input.volumeButton(key: key, pressed: pressed) }
        } else if !playVolume.held {
            updatePlayControls()
        }
        #if DEBUG
        volumeProbe?.event(up: up, pressed: pressed, cancelled: cancelled)
        #endif
    }

    func setScenePhase(_ phase: ScenePhase) {
        guard phase != scenePhase else { return }
        if phase == .inactive && sceneActive { playVolume.interrupted() }
        scenePhase = phase
        updatePlayControls()
    }

    // UIKit batches finger delivery with display updates. Keep that interval
    // short only while playing. Never schedule notes from the display callback.
    private final class FrameTarget: NSObject {
        @objc func frame() {}
    }
    private var playDisplay: CADisplayLink?

    private func updatePlayControls() {
        surface.isHidden = !(playMode && sceneActive)
        touches.isEnabled = playMode && sceneActive
        if playMode && sceneActive {
            if playDisplay == nil {
                let rate = Float((view.window?.screen ?? UIScreen.main).maximumFramesPerSecond)
                let link = CADisplayLink(target: FrameTarget(), selector: #selector(FrameTarget.frame))
                link.preferredFrameRateRange = CAFrameRateRange(minimum: rate, maximum: rate, preferred: rate)
                link.add(to: .main, forMode: .common)
                playDisplay = link
            }
        } else {
            playDisplay?.invalidate()
            playDisplay = nil
        }
        if playMode && sceneActive {
            playVolume.attach(to: view)
            volumeButtons.attach(to: view)
            #if DEBUG
            volumeProbe?.attach(to: view)
            #endif
        } else {
            showShift(false)
            if sceneActive {
                // Home is already usable. Only finish the volume gesture that opened it.
                if playVolume.held { return }
                if playVolume.settling {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.21) { [weak self] in
                        self?.updatePlayControls()
                    }
                    return
                }
            }
            volumeButtons.detach()
            if scenePhase == .background || sceneActive { playVolume.detach() }
            #if DEBUG
            if volumeProbe?.checksHomeRelease != true { volumeProbe?.removeFromSuperview() }
            #endif
        }
    }
    var onReturn: (() -> Void)?

    init(field: UIViewController, input: JammerFieldInput) {
        self.input = input
        touches = JammerFieldTouches(input: input)
        self.field = field
        super.init(nibName: nil, bundle: nil)
        touches.isEnabled = false
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // UIKit defers the first system-edge gesture while playing. The system
    // can still take a later gesture or interrupt audio for a call or alarm.
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { playMode ? .all : [] }
    override var prefersHomeIndicatorAutoHidden: Bool { playMode }

    func setPlayMode(_ active: Bool) {
        guard playMode != active else { return }
        playMode = active
        #if DEBUG
        volumeProbe?.mark("play \(active)")
        #endif
        updatePlayControls()
        #if DEBUG
        touchSoundProbe?.isAccessibilityElement = active
        touchSoundProbe?.accessibilityElementsHidden = !active
        #endif
        setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        stack.axis = .vertical
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
        ])
        editorPanel.axis = .vertical
        editorPanel.isLayoutMarginsRelativeArrangement = true
        stack.addArrangedSubview(editorPanel)
        editorPanel.isHidden = true
        addChild(field)
        stack.addArrangedSubview(field.view)
        surface.isHidden = !(playMode && sceneActive)
        surface.isMultipleTouchEnabled = true
        surface.accessibilityElementsHidden = true
        surface.translatesAutoresizingMaskIntoConstraints = false
        surface.addGestureRecognizer(touches)
        view.addSubview(surface)
        NSLayoutConstraint.activate([
            surface.topAnchor.constraint(equalTo: field.view.topAnchor),
            surface.bottomAnchor.constraint(equalTo: field.view.bottomAnchor),
            surface.leadingAnchor.constraint(equalTo: field.view.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: field.view.trailingAnchor)
        ])
        field.didMove(toParent: self)
        shiftIndicator.install(over: field.view, in: view)
        #if DEBUG
        volumeProbe?.runDisplayCheckIfRequested(input: input)
        if volumeProbe?.checksHomeRelease == true {
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                self?.handleVolumeButton(up: false, pressed: true, cancelled: false)
            }
        }
        #endif
    }

    #if DEBUG
    func updateTouchSoundProbe(_ phase: String) {
        loadViewIfNeeded()
        if touchSoundProbe == nil {
            let probe = UILabel()
            probe.translatesAutoresizingMaskIntoConstraints = false
            probe.isUserInteractionEnabled = false
            probe.isAccessibilityElement = playMode
            probe.accessibilityElementsHidden = !playMode
            probe.accessibilityIdentifier = "jammer.touchSoundProbe"
            probe.accessibilityLabel = "Free Play sound probe"
            view.addSubview(probe)
            NSLayoutConstraint.activate([
                probe.centerXAnchor.constraint(equalTo: field.view.centerXAnchor),
                probe.centerYAnchor.constraint(equalTo: field.view.centerYAnchor),
                probe.widthAnchor.constraint(equalToConstant: 2),
                probe.heightAnchor.constraint(equalToConstant: 2),
            ])
            touchSoundProbe = probe
        }
        touchSoundProbe?.accessibilityValue = phase
    }
    #endif

    func show(editor: UIViewController, title: String) {
        loadViewIfNeeded()
        hideEditor()
        self.editor = editor
        let back = UIButton(type: .system)
        back.setTitle("‹ Menu — \(title)", for: .normal)
        back.accessibilityIdentifier = "jammer.synthEditor.return"
        back.contentHorizontalAlignment = .leading
        back.addTarget(self, action: #selector(returnToMenu), for: .touchUpInside)
        editorPanel.addArrangedSubview(back)
        back.heightAnchor.constraint(equalToConstant: 44).isActive = true
        addChild(editor)
        editorPanel.addArrangedSubview(editor.view)
        editor.didMove(toParent: self)
        editorPanel.isHidden = false
        editorHeight = editorPanel.heightAnchor.constraint(equalTo: stack.heightAnchor, multiplier: 0.5)
        editorHeight?.isActive = true
    }

    func hideEditor() {
        editor?.willMove(toParent: nil)
        editor?.view.removeFromSuperview()
        editor?.removeFromParent()
        editor = nil
        for child in editorPanel.arrangedSubviews {
            editorPanel.removeArrangedSubview(child)
            child.removeFromSuperview()
        }
        editorHeight?.isActive = false
        editorHeight = nil
        editorPanel.isHidden = true
    }

    @objc private func returnToMenu() { onReturn?() }
}

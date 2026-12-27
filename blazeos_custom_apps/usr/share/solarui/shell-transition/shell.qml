import QtQuick
import QtQuick.Effects
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// BlazeOS SolarUI Dimension Shell Transition Overlay (GTA V Stepped 3-Beat Choreography)
// Spawned per-monitor on WlrLayer.Overlay before the outgoing shell stops so the bare
// compositor gray surface never flashes. Controlled via atomic JSON state at
// $SOLAR_RUNTIME_DIR/shell-transition.json, guarded by owner_pid liveness (1.5s),
// atomic-rename-safe reload timer (120ms), software-renderer fallback, and 45s ceiling.
ShellRoot {
    id: root

    readonly property string runtimeDir: Quickshell.env("SOLAR_RUNTIME_DIR")
        || ((Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/solar")
    readonly property string statePath: runtimeDir + "/shell-transition.json"
    readonly property string readyPath: runtimeDir + "/shell-transition-ready"
    readonly property bool forceSoftwareFallback: Quickshell.env("SOLAR_TRANSITION_NO_EFFECTS") === "1"

    property string phase: "zoom_out" // "zoom_out" | "zoom_in" | "abort"
    property int ownerPid: 0
    property string titleText: "Boyut değiştiriliyor..."
    property string targetLabel: ""
    property string wallpaperPath: ""
    property var capturesMap: ({})
    property var superWallpaper: null
    property bool softwareRhiDetected: false
    readonly property bool superActive: superWallpaper !== null
        && typeof superWallpaper === "object"
        && !root.forceSoftwareFallback
        && !root.softwareRhiDetected
    property string superDirection: "idle" // "idle" | "reverse" | "forward"
    property int superPhaseNonce: 0
    property bool superForwardFinished: false
    property real shaderTime: 2.5
    property real shaderPhaseStartTime: 2.5
    property real shaderPhaseTargetTime: 0.0
    property real shaderPhaseElapsedSec: 0.0
    property real shaderPhaseDurationSec: 1.8
    property bool shaderAnimating: false
    property bool exitStarted: false
    property bool readyMarked: false

    // Master animated presentation properties shared cleanly across every monitor window
    property real desktopScale: 1.0
    property real desktopOpacity: 1.0
    property real desktopRadius: 0.0
    property real wallpaperBlur: 0.0
    property real wallpaperScale: 1.02
    property real backdropOpacity: 1.0
    property real flashOpacity: 0.0
    property real vignetteOpacity: 0.12
    property real labelOpacity: 0.0
    property real labelBlur: 0.45
    property real labelScale: 0.94

    function fileUrl(path) {
        if (!path || path.length === 0) return ""
        if (path.startsWith("file://")) return path
        return "file://" + encodeURI(path).replace(/#/g, "%23").replace(/\?/g, "%3F")
    }

    function resolveCaptureForScreen(screenName) {
        if (!root.capturesMap || typeof root.capturesMap !== "object") return ""
        if (screenName && root.capturesMap[screenName]) return String(root.capturesMap[screenName])
        const keys = Object.keys(root.capturesMap)
        return keys.length > 0 ? String(root.capturesMap[keys[0]]) : ""
    }

    function applyStateJson(raw) {
        const trimmed = (raw || "").trim()
        if (trimmed.length === 0) return
        try {
            const st = JSON.parse(trimmed)
            if (typeof st.owner_pid === "number" && st.owner_pid > 1) {
                root.ownerPid = st.owner_pid
            }
            if (st.title) root.titleText = String(st.title)
            if (st.target_label !== undefined) root.targetLabel = String(st.target_label)
            if (st.wallpaper_path) root.wallpaperPath = String(st.wallpaper_path)
            if (st.captures && typeof st.captures === "object") root.capturesMap = st.captures
            if (st.super_wallpaper && typeof st.super_wallpaper === "object") {
                root.superWallpaper = st.super_wallpaper
            } else if (st.super_wallpaper === null) {
                root.superWallpaper = null
            }
            const nextPhase = st.phase ? String(st.phase) : "zoom_out"
            if (nextPhase !== root.phase) {
                root.phase = nextPhase
                if (nextPhase === "zoom_in") {
                    beginZoomIn()
                } else if (nextPhase === "abort") {
                    beginAbort()
                }
            }
        } catch (e) {
        }
    }

    function beginSuperZoomOut() {
        root.wallpaperBlur = 0.0
        root.wallpaperScale = 1.0
        root.flashOpacity = 0.0
        root.vignetteOpacity = 0.14
        root.superDirection = "reverse"
        root.superPhaseNonce += 1
        if (root.superWallpaper && root.superWallpaper.kind === "shader") {
            root.shaderTime = 2.5
            root.shaderPhaseStartTime = 2.5
            root.shaderPhaseTargetTime = 0.0
            root.shaderPhaseElapsedSec = 0.0
            root.shaderPhaseDurationSec = 1.75
            root.shaderAnimating = true
        }
        superZoomOutSeq.start()
    }

    function finishSuperForward() {
        if (root.superForwardFinished) return
        root.superForwardFinished = true
        superZoomInCeilingTimer.stop()
        root.shaderAnimating = false
        superDissolveSeq.start()
    }

    function beginZoomIn() {
        if (root.exitStarted) return
        root.exitStarted = true
        zoomOutSeq.stop()
        superZoomOutSeq.stop()
        breatheAnim.stop()
        if (root.superActive) {
            superZoomInLabelSeq.start()
            root.superDirection = "forward"
            root.superPhaseNonce += 1
            if (root.superWallpaper && root.superWallpaper.kind === "shader") {
                root.shaderPhaseStartTime = root.shaderTime
                root.shaderPhaseTargetTime = 2.5
                root.shaderPhaseElapsedSec = 0.0
                const distFrac = Math.min(1.0, Math.max(0.25, Math.abs(2.5 - root.shaderTime) / 2.5))
                root.shaderPhaseDurationSec = 1.85 * distFrac
                root.shaderAnimating = true
            }
            superZoomInCeilingTimer.start()
        } else {
            zoomInSeq.start()
        }
    }

    function beginAbort() {
        if (root.exitStarted) return
        root.exitStarted = true
        zoomOutSeq.stop()
        superZoomOutSeq.stop()
        breatheAnim.stop()
        root.shaderAnimating = false
        superZoomInCeilingTimer.stop()
        abortSeq.start()
    }

    // Smooth ease-in-out rewind & cubic ease-out forward driver for SuperWallpaper shaders
    FrameAnimation {
        id: shaderMotionDriver
        running: root.superActive
            && root.superWallpaper !== null
            && root.superWallpaper.kind === "shader"
            && root.shaderAnimating
        onTriggered: {
            const dt = Math.min(0.05, Math.max(0.0, frameTime))
            root.shaderPhaseElapsedSec += dt
            const p = Math.min(1.0, root.shaderPhaseElapsedSec / Math.max(0.25, root.shaderPhaseDurationSec))
            let eased = p
            if (root.superDirection === "reverse") {
                eased = p < 0.5 ? 2.0 * p * p : 1.0 - Math.pow(-2.0 * p + 2.0, 2.0) / 2.0
            } else {
                const inv = 1.0 - p
                eased = 1.0 - inv * inv * inv
            }
            root.shaderTime = root.shaderPhaseStartTime + (root.shaderPhaseTargetTime - root.shaderPhaseStartTime) * eased
            if (p >= 1.0) {
                root.shaderTime = root.shaderPhaseTargetTime
                root.shaderAnimating = false
                if (root.superDirection === "forward") {
                    root.finishSuperForward()
                }
            }
        }
    }

    // Guarantees SuperWallpaper forward dive always dissolves cleanly within Rust's 3400ms wait ceiling
    Timer {
        id: superZoomInCeilingTimer
        interval: 2950
        repeat: false
        running: false
        onTriggered: root.finishSuperForward()
    }

    Process {
        id: readyMarkerProc
        running: false
        command: ["/usr/bin/sh", "-c", ": > \"$1\"", "transition-ready", root.readyPath]
    }

    Process {
        id: ownerCheckProc
        running: false
        command: ["/usr/bin/sh", "-c", "test -d \"/proc/$1\"", "owner-check", String(root.ownerPid)]
        onExited: (exitCode) => {
            if (exitCode !== 0 && !root.exitStarted) {
                root.beginAbort()
            }
        }
    }

    Timer {
        id: ownerWatchTimer
        interval: 1500
        repeat: true
        running: root.ownerPid > 1 && !root.exitStarted
        onTriggered: {
            if (!ownerCheckProc.running) {
                ownerCheckProc.running = true
            }
        }
    }

    // Atomic-rename-safe state reload timer (FileView inode watch can miss atomic rename())
    Timer {
        id: stateSyncTimer
        interval: 120
        repeat: true
        running: !root.exitStarted
        onTriggered: stateView.reload()
    }

    // Hard 45-second safety ceiling: covers cold ii-p3drovfx QML builds & rollbacks while guaranteeing exit
    Timer {
        id: hardCeilingTimer
        interval: 45000
        repeat: false
        running: true
        onTriggered: Qt.quit()
    }

    FileView {
        id: stateView
        path: root.statePath
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            root.applyStateJson(text())
            if (!root.readyMarked) {
                root.readyMarked = true
                readyMarkerProc.running = true
                if (!root.exitStarted) {
                    if (root.superActive) {
                        root.beginSuperZoomOut()
                    } else {
                        zoomOutSeq.start()
                    }
                }
            }
        }
        onLoadFailed: {
            if (!root.readyMarked) {
                root.readyMarked = true
                readyMarkerProc.running = true
                root.beginAbort()
            }
        }
    }

    // Option 2A: Clean SuperWallpaper Choreography (no blur, no 1.34x zoom, no beat flashes)
    SequentialAnimation {
        id: superZoomOutSeq
        ParallelAnimation {
            NumberAnimation { target: root; property: "desktopScale"; to: 0.88; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "desktopRadius"; to: 20; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "desktopOpacity"; to: 0.0; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.22; duration: 320; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "labelOpacity"; to: 1.0; duration: 280; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "labelBlur"; to: 0.0; duration: 280; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "labelScale"; to: 1.0; duration: 280; easing.type: Easing.OutCubic }
        }
    }

    ParallelAnimation {
        id: superZoomInLabelSeq
        NumberAnimation { target: root; property: "desktopOpacity"; to: 0.0; duration: 160; easing.type: Easing.OutCubic }
        NumberAnimation { target: root; property: "labelOpacity"; to: 0.0; duration: 220; easing.type: Easing.OutCubic }
        NumberAnimation { target: root; property: "labelScale"; to: 1.04; duration: 220; easing.type: Easing.OutCubic }
        NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.06; duration: 260; easing.type: Easing.OutCubic }
    }

    SequentialAnimation {
        id: superDissolveSeq
        ParallelAnimation {
            NumberAnimation { target: root; property: "backdropOpacity"; to: 0.0; duration: 240; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.0; duration: 240; easing.type: Easing.OutCubic }
        }
        ScriptAction { script: Qt.quit() }
    }

    // Phase 1: GTA V 3-Beat Stepped Zoom-Out (1.00 -> 0.86 -> 0.72 -> 0.56)
    SequentialAnimation {
        id: zoomOutSeq

        // Beat 1
        ParallelAnimation {
            NumberAnimation { target: root; property: "desktopScale"; to: 0.86; duration: 175; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "desktopRadius"; to: 18; duration: 175; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.34; duration: 175; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.32; duration: 175 }
            SequentialAnimation {
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.16; duration: 45; easing.type: Easing.OutQuad }
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.0; duration: 130; easing.type: Easing.OutCubic }
            }
        }
        PauseAnimation { duration: 45 }

        // Beat 2
        ParallelAnimation {
            NumberAnimation { target: root; property: "desktopScale"; to: 0.72; duration: 175; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "desktopRadius"; to: 26; duration: 175; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.64; duration: 175; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.05; duration: 175; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.48; duration: 175 }
            SequentialAnimation {
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.14; duration: 45; easing.type: Easing.OutQuad }
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.0; duration: 130; easing.type: Easing.OutCubic }
            }
        }
        PauseAnimation { duration: 45 }

        // Beat 3: desktop recedes into blurred depth, dimension label materializes
        ParallelAnimation {
            NumberAnimation { target: root; property: "desktopScale"; to: 0.56; duration: 200; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "desktopOpacity"; to: 0.0; duration: 200; easing.type: Easing.InQuad }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.88; duration: 220; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.08; duration: 220; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.58; duration: 200 }
            NumberAnimation { target: root; property: "labelOpacity"; to: 1.0; duration: 240; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "labelBlur"; to: 0.0; duration: 240; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "labelScale"; to: 1.0; duration: 240; easing.type: Easing.OutCubic }
            SequentialAnimation {
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.18; duration: 45; easing.type: Easing.OutQuad }
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.0; duration: 155; easing.type: Easing.OutCubic }
            }
        }

        ScriptAction {
            script: {
                if (root.phase === "zoom_in") {
                    root.beginZoomIn()
                } else if (root.phase === "abort") {
                    root.beginAbort()
                } else {
                    breatheAnim.start()
                }
            }
        }
    }

    // Phase 2: Gentle atmospheric breathing while target shell mounts invisibly underneath
    SequentialAnimation {
        id: breatheAnim
        loops: Animation.Infinite
        ParallelAnimation {
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.11; duration: 1600; easing.type: Easing.InOutSine }
            NumberAnimation { target: root; property: "labelScale"; to: 1.02; duration: 1600; easing.type: Easing.InOutSine }
        }
        ParallelAnimation {
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.07; duration: 1600; easing.type: Easing.InOutSine }
            NumberAnimation { target: root; property: "labelScale"; to: 0.99; duration: 1600; easing.type: Easing.InOutSine }
        }
    }

    // Phase 3: Label & any remaining frozen capture dissolve + 3-Beat Stepped Zoom-In Portal Reveal
    SequentialAnimation {
        id: zoomInSeq

        ParallelAnimation {
            NumberAnimation { target: root; property: "desktopOpacity"; to: 0.0; duration: 150; easing.type: Easing.InQuad }
            NumberAnimation { target: root; property: "labelBlur"; to: 1.0; duration: 170; easing.type: Easing.InQuad }
            NumberAnimation { target: root; property: "labelOpacity"; to: 0.0; duration: 170; easing.type: Easing.InQuad }
            NumberAnimation { target: root; property: "labelScale"; to: 1.08; duration: 170; easing.type: Easing.InQuad }
        }

        // Beat 1 In
        ParallelAnimation {
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.16; duration: 155; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.52; duration: 155; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "backdropOpacity"; to: 0.80; duration: 155; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.38; duration: 155 }
            SequentialAnimation {
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.14; duration: 40; easing.type: Easing.OutQuad }
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.0; duration: 115; easing.type: Easing.OutCubic }
            }
        }
        PauseAnimation { duration: 40 }

        // Beat 2 In
        ParallelAnimation {
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.24; duration: 155; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.22; duration: 155; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "backdropOpacity"; to: 0.44; duration: 155; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.18; duration: 155 }
            SequentialAnimation {
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.12; duration: 40; easing.type: Easing.OutQuad }
                NumberAnimation { target: root; property: "flashOpacity"; to: 0.0; duration: 115; easing.type: Easing.OutCubic }
            }
        }
        PauseAnimation { duration: 35 }

        // Beat 3 Final Descent directly onto live new desktop
        ParallelAnimation {
            NumberAnimation { target: root; property: "wallpaperScale"; to: 1.34; duration: 190; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "wallpaperBlur"; to: 0.0; duration: 190; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "backdropOpacity"; to: 0.0; duration: 190; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.0; duration: 190 }
        }

        ScriptAction { script: Qt.quit() }
    }

    // Fast clean fade-out when switch fails / aborts
    SequentialAnimation {
        id: abortSeq
        ParallelAnimation {
            NumberAnimation { target: root; property: "labelOpacity"; to: 0.0; duration: 160 }
            NumberAnimation { target: root; property: "desktopOpacity"; to: 0.0; duration: 160 }
            NumberAnimation { target: root; property: "backdropOpacity"; to: 0.0; duration: 180 }
            NumberAnimation { target: root; property: "vignetteOpacity"; to: 0.0; duration: 180 }
        }
        ScriptAction { script: Qt.quit() }
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: win
            required property var modelData
            screen: modelData

            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "solar-shell-transition"
            exclusionMode: ExclusionMode.Ignore

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            color: "transparent"

            readonly property string screenCapturePath: root.resolveCaptureForScreen(modelData ? modelData.name : "")

            Item {
                id: stageRoot
                anchors.fill: parent
                opacity: root.backdropOpacity
                clip: true
                readonly property bool isSoftwareRhi: GraphicsInfo.api === GraphicsInfo.Software
                readonly property bool useEffects: !root.forceSoftwareFallback && !isSoftwareRhi
                onIsSoftwareRhiChanged: {
                    if (isSoftwareRhi && !root.softwareRhiDetected) {
                        root.softwareRhiDetected = true
                        if (root.phase === "zoom_in") {
                            root.finishSuperForward()
                        }
                    }
                }
                Component.onCompleted: {
                    if (isSoftwareRhi && !root.softwareRhiDetected) {
                        root.softwareRhiDetected = true
                    }
                }

                // Base deep cosmic backdrop prevents any edge bleed while scaling wallpaper
                Rectangle {
                    anchors.fill: parent
                    color: "#070b14"
                }

                // Scaled wallpaper container: applies root.wallpaperScale to BOTH GPU MultiEffect and fallback Image!
                Item {
                    id: wpStage
                    anchors.fill: parent
                    scale: root.superActive && stageRoot.useEffects ? 1.0 : root.wallpaperScale
                    transformOrigin: Item.Center

                    readonly property bool superVideoOn: root.superActive
                        && stageRoot.useEffects
                        && root.superWallpaper !== null
                        && root.superWallpaper.kind === "video"
                    readonly property bool superShaderOn: root.superActive
                        && stageRoot.useEffects
                        && root.superWallpaper !== null
                        && root.superWallpaper.kind === "shader"

                    Image {
                        id: wpImg
                        anchors.fill: parent
                        source: {
                            if (wpStage.superVideoOn) {
                                return root.fileUrl(root.superDirection === "reverse"
                                    ? (root.superWallpaper.last_frame || root.wallpaperPath)
                                    : (root.superWallpaper.first_frame || root.wallpaperPath))
                            }
                            if (wpStage.superShaderOn && root.superWallpaper.poster) {
                                return root.fileUrl(root.superWallpaper.poster)
                            }
                            return root.fileUrl(root.wallpaperPath)
                        }
                        fillMode: Image.PreserveAspectCrop
                        asynchronous: false
                        smooth: true
                        visible: (!wpStage.superShaderOn || !superShaderLoader.shaderReady)
                            && (wpStage.superVideoOn || wpStage.superShaderOn || wpBlurLoader.status !== Loader.Ready)
                    }

                    Loader {
                        id: wpBlurLoader
                        anchors.fill: parent
                        active: !root.superActive && stageRoot.useEffects && wpImg.status === Image.Ready
                        sourceComponent: MultiEffect {
                            source: wpImg
                            blurEnabled: true
                            blurMax: 64
                            blur: root.wallpaperBlur
                            saturation: -0.08 * root.wallpaperBlur
                            brightness: -0.10 * root.wallpaperBlur
                        }
                    }

                    // Option 2A: Crisp SuperWallpaper Video Rewind -> Mirror-Seek Forward Layer
                    Item {
                        id: superVideoHost
                        anchors.fill: parent
                        visible: wpStage.superVideoOn

                        property var dynamicVideoItem: null
                        property var dynamicPlayer: null
                        property int pendingSeekMs: -1
                        property string activeDirection: ""
                        property bool reverseCompleted: false

                        function ensurePlayer() {
                            if (dynamicPlayer) return dynamicPlayer
                            try {
                                const item = Qt.createQmlObject(
                                    'import QtQuick\n' +
                                    'import QtMultimedia\n' +
                                    'Item {\n' +
                                    '  anchors.fill: parent\n' +
                                    '  property alias player: mp\n' +
                                    '  property bool videoReady: false\n' +
                                    '  signal mediaLoaded()\n' +
                                    '  signal mediaFinished()\n' +
                                    '  signal mediaError()\n' +
                                    '  VideoOutput { id: vo; anchors.fill: parent; fillMode: VideoOutput.PreserveAspectCrop }\n' +
                                    '  MediaPlayer {\n' +
                                    '    id: mp\n' +
                                    '    videoOutput: vo\n' +
                                    '    loops: 1\n' +
                                    '    onPositionChanged: (pos) => { if (pos > 0 && !videoReady) videoReady = true }\n' +
                                    '    onMediaStatusChanged: {\n' +
                                    '      if (mediaStatus === MediaPlayer.LoadedMedia || mediaStatus === MediaPlayer.BufferedMedia) { videoReady = true; mediaLoaded() }\n' +
                                    '      if (mediaStatus === MediaPlayer.EndOfMedia) { mediaFinished() }\n' +
                                    '    }\n' +
                                    '    onErrorOccurred: (err, errStr) => { mediaError() }\n' +
                                    '  }\n' +
                                    '}\n',
                                    superVideoHost,
                                    "ShellSuperVideo"
                                )
                                item.mediaLoaded.connect(function() {
                                    if (superVideoHost.pendingSeekMs > 0 && superVideoHost.dynamicPlayer) {
                                        const mpRef = superVideoHost.dynamicPlayer
                                        const dur = mpRef.duration
                                        const clampedMs = (dur > 60)
                                            ? Math.min(superVideoHost.pendingSeekMs, Math.max(0, Math.round(dur) - 60))
                                            : 0
                                        superVideoHost.pendingSeekMs = -1
                                        if (clampedMs > 0) {
                                            mpRef.position = clampedMs
                                        }
                                    }
                                })
                                item.mediaFinished.connect(function() {
                                    if (superVideoHost.activeDirection === "reverse") {
                                        superVideoHost.reverseCompleted = true
                                    } else if (superVideoHost.activeDirection === "forward") {
                                        root.finishSuperForward()
                                    }
                                })
                                item.mediaError.connect(function() {
                                    if (superVideoHost.activeDirection === "forward") {
                                        root.finishSuperForward()
                                    }
                                })
                                superVideoHost.dynamicVideoItem = item
                                superVideoHost.dynamicPlayer = item.player
                                return item.player
                            } catch (e) {
                                if (root.superDirection === "forward") {
                                    root.finishSuperForward()
                                }
                                return null
                            }
                        }

                        function syncDirection() {
                            if (!wpStage.superVideoOn || !root.superWallpaper) return
                            const dir = root.superDirection
                            if (dir === "idle" || dir === activeDirection) return
                            const mp = ensurePlayer()
                            if (!mp) return
                            if (dir === "reverse") {
                                activeDirection = "reverse"
                                reverseCompleted = false
                                pendingSeekMs = -1
                                mp.playbackRate = 1.0
                                mp.source = root.fileUrl(root.superWallpaper.reverse_video || "")
                                mp.play()
                            } else if (dir === "forward") {
                                const fwdUrl = root.fileUrl((root.superWallpaper && root.superWallpaper.forward_video) || "")
                                const revDur = mp.duration
                                const revPos = mp.position
                                activeDirection = "forward"
                                if (!fwdUrl || (!reverseCompleted && revPos <= 0)) {
                                    // Fast switch finished before rewind even advanced a frame (or missing clip):
                                    // dissolve smoothly onto the new desktop without snapping to Frame 0 or stalling.
                                    mp.stop()
                                    root.finishSuperForward()
                                    return
                                }
                                const mirrorMs = (!reverseCompleted && revDur > 0 && revPos > 0 && revPos < revDur * 0.92)
                                    ? Math.max(0, Math.round(revDur - revPos))
                                    : 0
                                pendingSeekMs = mirrorMs
                                mp.stop()
                                mp.playbackRate = 1.0
                                mp.source = fwdUrl
                                mp.play()
                            }
                        }

                        // Smooth tail playbackRate ease-out when the video does not bake cubic ease-out
                        Timer {
                            interval: 33
                            repeat: true
                            running: wpStage.superVideoOn
                                && superVideoHost.activeDirection === "forward"
                                && !(root.superWallpaper && root.superWallpaper.baked_ease_out)
                                && !!superVideoHost.dynamicPlayer
                                && !root.superForwardFinished
                            onTriggered: {
                                const mp = superVideoHost.dynamicPlayer
                                if (!mp || mp.duration <= 0) return
                                const frac = mp.position / mp.duration
                                if (frac > 0.72) {
                                    const tail = Math.min(1.0, Math.max(0.0, (frac - 0.72) / 0.28))
                                    mp.playbackRate = Math.max(0.44, 1.0 - 0.56 * tail * tail)
                                } else if (mp.playbackRate !== 1.0) {
                                    mp.playbackRate = 1.0
                                }
                            }
                        }

                        Connections {
                            target: root
                            function onSuperPhaseNonceChanged() { superVideoHost.syncDirection() }
                        }
                        Component.onCompleted: superVideoHost.syncDirection()
                    }

                    // Option 2A: Crisp SuperWallpaper Shader Rewind -> Ease-Out Forward Layer (ABI v1)
                    Loader {
                        id: superShaderLoader
                        anchors.fill: parent
                        active: wpStage.superShaderOn
                        property bool shaderReady: false
                        onActiveChanged: if (!active) shaderReady = false
                        sourceComponent: ShaderEffect {
                            anchors.fill: parent
                            blending: false
                            property real uTime: root.shaderTime
                            property real uSpeed: (root.superWallpaper && typeof root.superWallpaper.speed === "number")
                                ? root.superWallpaper.speed : 1.0
                            property real uDarkMode: (root.superWallpaper && root.superWallpaper.dark_mode) ? 1.0 : 0.0
                            property vector2d uResolution: Qt.vector2d(Math.max(1, width), Math.max(1, height))
                            property color uAccent: (root.superWallpaper && root.superWallpaper.accent_hex)
                                ? root.superWallpaper.accent_hex : "#38bdf8"
                            fragmentShader: root.fileUrl((root.superWallpaper && root.superWallpaper.shader_path) || "")
                            onStatusChanged: {
                                if (status === ShaderEffect.Compiled) {
                                    superShaderLoader.shaderReady = true
                                } else if (status === ShaderEffect.Error) {
                                    superShaderLoader.shaderReady = false
                                    if (root.superDirection === "forward") {
                                        root.finishSuperForward()
                                    }
                                }
                            }
                        }
                    }
                }

                // Atmospheric dark veil & vignette
                Rectangle {
                    anchors.fill: parent
                    gradient: Gradient {
                        GradientStop { position: 0.0; color: Qt.rgba(0.02, 0.04, 0.09, root.vignetteOpacity * 0.95) }
                        GradientStop { position: 0.5; color: Qt.rgba(0.03, 0.06, 0.13, root.vignetteOpacity * 0.55) }
                        GradientStop { position: 1.0; color: Qt.rgba(0.01, 0.02, 0.06, root.vignetteOpacity * 1.0) }
                    }
                }

                // Frozen pre-switch live desktop plane receding in 3 GTA V stepped beats
                Item {
                    id: desktopFrame
                    anchors.centerIn: parent
                    width: parent.width
                    height: parent.height
                    scale: root.desktopScale
                    opacity: root.desktopOpacity
                    visible: root.desktopOpacity > 0.005 && capImg.status === Image.Ready

                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: -2
                        radius: root.desktopRadius + 2
                        color: "transparent"
                        border.width: root.desktopRadius > 1 ? 1.5 : 0
                        border.color: Qt.rgba(0.62, 0.82, 1.0, 0.30)
                    }

                    Image {
                        id: capImg
                        anchors.fill: parent
                        source: root.fileUrl(win.screenCapturePath)
                        fillMode: Image.PreserveAspectCrop
                        asynchronous: false
                        cache: false
                        smooth: true
                    }
                }

                // Crisp beat flash pulse on each stepped camera movement
                Rectangle {
                    anchors.fill: parent
                    color: Qt.rgba(0.76, 0.89, 1.0, root.flashOpacity)
                    visible: root.flashOpacity > 0.002
                }

                // Centered Dimension Transition Label (gracefully renders directly if MultiEffect unavailable)
                Item {
                    id: labelHost
                    anchors.centerIn: parent
                    width: Math.min(parent.width - 64, 640)
                    height: 220
                    scale: root.labelScale
                    opacity: root.labelOpacity
                    visible: root.labelOpacity > 0.005

                    Item {
                        id: labelContent
                        anchors.fill: parent
                        visible: labelBlurLoader.status !== Loader.Ready

                        Column {
                            id: labelCol
                            anchors.centerIn: parent
                            spacing: 12

                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: root.titleText
                                color: "#f8fafc"
                                font.family: "DM Sans"
                                font.pixelSize: 34
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.4
                            }

                            Rectangle {
                                anchors.horizontalCenter: parent.horizontalCenter
                                visible: root.targetLabel.length > 0
                                radius: 999
                                color: Qt.rgba(0.15, 0.50, 0.96, 0.24)
                                border.width: 1
                                border.color: Qt.rgba(0.54, 0.80, 1.0, 0.45)
                                width: targetTxt.implicitWidth + 32
                                height: 32

                                Text {
                                    id: targetTxt
                                    anchors.centerIn: parent
                                    text: root.targetLabel
                                    color: "#dbeafe"
                                    font.family: "DM Sans"
                                    font.pixelSize: 13
                                    font.weight: Font.Medium
                                    font.letterSpacing: 0.6
                                }
                            }
                        }
                    }

                    Loader {
                        id: labelBlurLoader
                        anchors.fill: parent
                        active: stageRoot.useEffects
                        sourceComponent: MultiEffect {
                            source: labelContent
                            blurEnabled: root.labelBlur > 0.01
                            blurMax: 32
                            blur: root.labelBlur
                            shadowEnabled: true
                            shadowColor: Qt.rgba(0.0, 0.0, 0.0, 0.55)
                            shadowBlur: 0.6
                            shadowVerticalOffset: 4
                        }
                    }
                }
            }
        }
    }
}

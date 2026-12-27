import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// SolarWallpaper Continuous Loop Background Layer (WlrLayer.Background + optional
// WlrLayer.Bottom companion for unpatched shells).
// Uses empty mask: Region {} so desktop clicks and compositor gestures pass through cleanly,
// and relies exclusively on inotify-backed FileView changes with zero polling timers.
ShellRoot {
    id: root

    readonly property string runtimeDir: (Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/solar"
    readonly property bool needBottomLayer: Quickshell.env("SOLAR_WP_NEED_BOTTOM_LAYER") === "1"

    property string backend: "frame_ring"
    property bool isPaused: false
    property bool qtMultimediaFailed: false
    property bool shaderFailed: false
    property bool anySurfaceSoftwareRhi: false
    property string videoPath: ""
    property string shaderPath: ""
    property real shaderSpeed: 1.0
    property bool shaderSoftwareMode: false
    property bool darkMode: true
    property real animatedDarkMode: root.darkMode ? 1.0 : 0.0
    property bool themeMorphing: false
    property string accentHex: "#38bdf8"
    property color animatedAccent: Qt.color(root.accentHex || "#38bdf8")
    property bool accentMorphing: false
    property string motionMode: "loop" // "loop" | "super_forward" | "super_reverse" | "super_rest"
    property int motionNonce: -1
    property int motionDurationMs: 2500
    property bool burstActive: false
    property real burstElapsedMs: 0.0
    property real burstStartTime: 0.0
    property real burstTargetTime: 2.5
    property real shaderTime: 0.0
    property string posterPath: ""
    property string ringManifestPath: ""
    property int frameFps: 24
    property var ringFrames: []
    property int ringIdx: 0
    property int renderWidth: 1920
    property int renderHeight: 1080
    property string currentFramePath: ""
    property string currentFrameSeq: ""

    Behavior on animatedDarkMode {
        NumberAnimation {
            duration: 450
            easing.type: Easing.InOutCubic
            onRunningChanged: root.themeMorphing = running
        }
    }

    Behavior on animatedAccent {
        ColorAnimation {
            duration: 450
            easing.type: Easing.InOutCubic
            onRunningChanged: root.accentMorphing = running
        }
    }

    function stepShaderClock(dtSec) {
        const dt = Math.min(Math.max(dtSec, 0.0), 0.1)
        if (root.motionMode === "loop") {
            root.shaderTime = (root.shaderTime + dt * root.shaderSpeed) % 3600.0
            return
        }
        if (!root.burstActive) {
            return
        }
        const dur = Math.max(250.0, root.motionDurationMs)
        root.burstElapsedMs += dt * 1000.0
        const p = Math.min(1.0, Math.max(0.0, root.burstElapsedMs / dur))
        if (root.motionMode === "super_forward") {
            // Exact cubic ease-out sweep to canonical open pose (t=2.5), halting at 0% idle GPU
            const inv = 1.0 - p
            const eased = 1.0 - inv * inv * inv
            root.shaderTime = root.burstStartTime + (root.burstTargetTime - root.burstStartTime) * eased
        } else if (root.motionMode === "super_reverse") {
            // Smooth ease-in-out rewind all the way back to canonical lock pose (t=0.0)
            const eased = p < 0.5 ? 2.0 * p * p : 1.0 - Math.pow(-2.0 * p + 2.0, 2.0) / 2.0
            root.shaderTime = root.burstStartTime + (root.burstTargetTime - root.burstStartTime) * eased
        }
        if (p >= 1.0) {
            root.shaderTime = root.burstTargetTime
            root.burstActive = false
        }
    }

    readonly property bool shaderClockActive: root.backend === "shader"
        && !root.shaderFailed
        && !root.anySurfaceSoftwareRhi
        && root.shaderPath.length > 0
        && !root.isPaused
        && (root.motionMode === "loop" || root.burstActive || root.themeMorphing || root.accentMorphing)

    FrameAnimation {
        id: shaderFrameAnim
        running: root.shaderClockActive && !root.shaderSoftwareMode
        onTriggered: root.stepShaderClock(frameTime)
    }

    Timer {
        id: shaderSwTimer
        interval: Math.max(50, Math.round(1000 / Math.max(1, root.frameFps)))
        repeat: true
        running: root.shaderClockActive && root.shaderSoftwareMode
        onTriggered: root.stepShaderClock(interval / 1000.0)
    }

    function signalQtMultimediaFallback() {
        if (root.qtMultimediaFailed) return
        root.qtMultimediaFailed = true
        root.backend = "frame_ring"
        fallbackProc.running = true
    }

    Process {
        id: fallbackProc
        running: false
        command: [
            "/usr/bin/sh",
            "-c",
            "mkdir -p \"$1\" && : > \"$1/swp_backend_fallback\"",
            "swp-fallback",
            root.runtimeDir
        ]
    }

    FileView {
        id: stateView
        path: root.runtimeDir + "/swp_state.json"
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            const raw = text().trim()
            if (raw.length === 0) return
            try {
                const st = JSON.parse(raw)
                const prevPoster = root.posterPath
                const prevShader = root.shaderPath
                if (st.backend && (st.backend === "shader" || !root.qtMultimediaFailed)) {
                    root.backend = st.backend
                }
                root.isPaused = !!st.paused
                root.videoPath = st.video_path ? String(st.video_path) : ""
                root.shaderPath = st.shader_path ? String(st.shader_path) : ""
                if (root.shaderPath !== prevShader) {
                    root.shaderFailed = false
                    root.shaderTime = 0.0
                }
                if (typeof st.shader_speed === "number" && st.shader_speed > 0) {
                    root.shaderSpeed = st.shader_speed
                } else {
                    root.shaderSpeed = 1.0
                }
                root.shaderSoftwareMode = !!st.shader_software_mode
                if (typeof st.dark_mode === "boolean") {
                    root.darkMode = st.dark_mode
                }
                if (st.accent_hex && String(st.accent_hex).length > 0) {
                    root.accentHex = String(st.accent_hex)
                }
                const nextMotion = st.motion_mode ? String(st.motion_mode) : "loop"
                const nextDur = (typeof st.motion_duration_ms === "number" && st.motion_duration_ms >= 250)
                    ? Math.round(st.motion_duration_ms)
                    : 2500
                const nextNonce = (typeof st.motion_nonce === "number") ? Math.round(st.motion_nonce) : 0
                root.motionMode = nextMotion
                root.motionDurationMs = nextDur
                if (nextMotion === "super_forward" || nextMotion === "super_reverse") {
                    if (nextNonce !== root.motionNonce || root.shaderPath !== prevShader) {
                        root.motionNonce = nextNonce
                        root.burstElapsedMs = 0.0
                        if (nextMotion === "super_forward") {
                            root.burstStartTime = 0.0
                            root.burstTargetTime = 2.5
                            root.shaderTime = 0.0
                        } else {
                            root.burstStartTime = (root.shaderTime > 0.05 && root.shaderTime <= 2.55)
                                ? root.shaderTime
                                : 2.5
                            root.burstTargetTime = 0.0
                        }
                        root.burstActive = true
                    }
                } else {
                    root.motionNonce = nextNonce
                    root.burstActive = false
                }
                if (st.poster_path !== undefined) {
                    root.posterPath = String(st.poster_path || "")
                }
                if (st.fps > 0) root.frameFps = st.fps
                if (st.width > 0) root.renderWidth = st.width
                if (st.height > 0) root.renderHeight = st.height
                root.ringManifestPath = st.ring_manifest_path ? String(st.ring_manifest_path) : ""
                if (!root.ringManifestPath) {
                    root.ringFrames = []
                    root.ringIdx = 0
                }
                if (root.posterPath && (!root.currentFramePath || root.posterPath !== prevPoster)) {
                    root.currentFramePath = root.posterPath
                    root.currentFrameSeq = "poster:" + root.posterPath
                }
            } catch (e) {
            }
        }
    }

    FileView {
        id: ringManifestView
        path: root.ringManifestPath
        watchChanges: root.ringManifestPath.length > 0
        onFileChanged: reload()
        onLoaded: {
            const raw = text().trim()
            if (raw.length === 0) return
            try {
                const ring = JSON.parse(raw)
                if (ring.fps > 0) root.frameFps = ring.fps
                if (Array.isArray(ring.frames) && ring.frames.length > 0) {
                    root.ringFrames = ring.frames
                    root.ringIdx = 0
                    root.currentFramePath = ring.frames[0]
                    root.currentFrameSeq = "ring-0"
                }
            } catch (e) {
            }
        }
    }

    Timer {
        id: ringTimer
        interval: Math.max(33, Math.round(1000 / Math.max(1, root.frameFps)))
        repeat: true
        running: (root.backend === "frame_ring" || root.qtMultimediaFailed)
            && !root.isPaused
            && root.ringFrames.length > 1
        onTriggered: {
            if (root.ringFrames.length === 0) return
            root.ringIdx = (root.ringIdx + 1) % root.ringFrames.length
            root.currentFramePath = root.ringFrames[root.ringIdx]
            root.currentFrameSeq = "ring-" + root.ringIdx
        }
    }

    FileView {
        id: framePointer
        path: root.runtimeDir + "/swp_frame.txt"
        watchChanges: root.ringFrames.length === 0
        onFileChanged: reload()
        onLoaded: {
            if (root.ringFrames.length > 0) return
            const raw = text().trim()
            if (raw.length === 0) return
            const sep = raw.indexOf("|")
            const seq = sep >= 0 ? raw.slice(0, sep) : raw
            const p = sep >= 0 ? raw.slice(sep + 1) : raw
            if (p.length > 0 && seq !== root.currentFrameSeq) {
                root.currentFramePath = p
                root.currentFrameSeq = seq
            }
        }
    }

    Component {
        id: wallpaperLayerBody

        Item {
            id: surface
            anchors.fill: parent

            property bool showSlotA: true
            property bool mediaSyncQueued: false
            property string activeVideoSource: ""
            property var dynamicVideoItem: null
            property var dynamicPlayer: null
            readonly property bool softwareRhi: GraphicsInfo.api === GraphicsInfo.Software
            readonly property bool gpuShadersAvailable: GraphicsInfo.api !== GraphicsInfo.Unknown
                && GraphicsInfo.api !== GraphicsInfo.Software
            readonly property bool wantShader: root.backend === "shader"
                && surface.gpuShadersAvailable
                && !root.shaderFailed
                && root.shaderPath.length > 0

            onSoftwareRhiChanged: {
                if (surface.softwareRhi) {
                    root.anySurfaceSoftwareRhi = true
                }
            }
            readonly property bool wantQtMultimedia: root.backend === "qtmultimedia"
                && !root.qtMultimediaFailed
                && root.videoPath.length > 0

            Image {
                id: imgA
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: false
                sourceSize: Qt.size(root.renderWidth, root.renderHeight)
                z: surface.showSlotA ? 2 : 1
                visible: true
            }

            Image {
                id: imgB
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: false
                sourceSize: Qt.size(root.renderWidth, root.renderHeight)
                z: surface.showSlotA ? 1 : 2
                visible: true
            }

            Item {
                id: videoHost
                anchors.fill: parent
                z: 3
                visible: !!surface.dynamicVideoItem
                opacity: (!!surface.dynamicVideoItem && !!surface.dynamicVideoItem.videoReady) ? 1.0 : 0.0
            }

            Loader {
                id: shaderHost
                anchors.fill: parent
                z: 3
                active: surface.wantShader
                visible: active
                sourceComponent: Component {
                    ShaderEffect {
                        id: liveShader
                        anchors.fill: parent
                        blending: false
                        fragmentShader: "file://" + root.shaderPath
                        opacity: status === ShaderEffect.Compiled ? 1.0 : 0.0

                        property real uTime: root.shaderTime
                        property real uSpeed: root.shaderSpeed
                        property real uDarkMode: root.animatedDarkMode
                        property vector2d uResolution: Qt.vector2d(Math.max(1, width), Math.max(1, height))
                        property color uAccent: root.animatedAccent

                        Component.onCompleted: {
                            if (status === ShaderEffect.Error) {
                                console.warn("SolarWallpaper shader error on init:", log)
                                root.shaderFailed = true
                            }
                        }

                        onStatusChanged: {
                            if (status === ShaderEffect.Error) {
                                console.warn("SolarWallpaper shader error:", log)
                                root.shaderFailed = true
                            }
                        }
                    }
                }
            }

            function loadNextFrame() {
                if (!root.currentFramePath) return
                const url = "file://" + root.currentFramePath
                if (surface.showSlotA) {
                    imgB.source = url
                } else {
                    imgA.source = url
                }
            }

            function syncMediaState() {
                if (!surface.dynamicPlayer) return
                try {
                    if (root.isPaused) {
                        surface.dynamicPlayer.pause()
                    } else {
                        surface.dynamicPlayer.play()
                    }
                } catch (e) {
                    destroyQtMultimedia()
                    root.signalQtMultimediaFallback()
                }
            }

            function destroyQtMultimedia() {
                surface.activeVideoSource = ""
                if (surface.dynamicVideoItem) {
                    try { surface.dynamicVideoItem.destroy() } catch (e) {}
                    surface.dynamicVideoItem = null
                }
                if (surface.dynamicPlayer) {
                    try { surface.dynamicPlayer.destroy() } catch (e) {}
                    surface.dynamicPlayer = null
                }
            }

            function scheduleMediaSync() {
                if (surface.mediaSyncQueued) return
                surface.mediaSyncQueued = true
                Qt.callLater(function() {
                    surface.mediaSyncQueued = false
                    surface.ensureQtMultimedia()
                })
            }

            function ensureQtMultimedia() {
                if (!surface.wantQtMultimedia) {
                    destroyQtMultimedia()
                    return
                }
                if (surface.dynamicPlayer) {
                    if (surface.activeVideoSource !== root.videoPath) {
                        surface.activeVideoSource = root.videoPath
                        try {
                            surface.dynamicPlayer.source = "file://" + root.videoPath
                        } catch (e) {
                            destroyQtMultimedia()
                            root.signalQtMultimediaFallback()
                            return
                        }
                    }
                    syncMediaState()
                    return
                }
                try {
                    const container = Qt.createQmlObject(
                        'import QtQuick\n' +
                        'import QtMultimedia\n' +
                        'VideoOutput {\n' +
                        '  id: vo\n' +
                        '  anchors.fill: parent\n' +
                        '  fillMode: VideoOutput.PreserveAspectCrop\n' +
                        '  property alias player: mp\n' +
                        '  readonly property bool videoReady: mp.hasVideo && (mp.playbackState === MediaPlayer.PlayingState || mp.mediaStatus === MediaPlayer.BufferedMedia || mp.mediaStatus === MediaPlayer.LoadedMedia)\n' +
                        '  MediaPlayer {\n' +
                        '    id: mp\n' +
                        '    videoOutput: vo\n' +
                        '    loops: MediaPlayer.Infinite\n' +
                        '  }\n' +
                        '}\n',
                        videoHost,
                        "SolarWallpaperQtMultimedia"
                    )
                    surface.dynamicVideoItem = container
                    surface.dynamicPlayer = container.player
                    surface.dynamicPlayer.errorOccurred.connect(function() {
                        destroyQtMultimedia()
                        root.signalQtMultimediaFallback()
                    })
                    surface.activeVideoSource = root.videoPath
                    surface.dynamicPlayer.source = "file://" + root.videoPath
                    syncMediaState()
                } catch (e) {
                    destroyQtMultimedia()
                    root.signalQtMultimediaFallback()
                }
            }

            Component.onCompleted: {
                if (surface.softwareRhi) {
                    root.anySurfaceSoftwareRhi = true
                }
                const initPath = root.currentFramePath || root.posterPath
                if (initPath) {
                    imgA.source = "file://" + initPath
                }
                scheduleMediaSync()
            }

            Component.onDestruction: destroyQtMultimedia()

            Connections {
                target: root
                function onCurrentFrameSeqChanged() { surface.loadNextFrame() }
                function onBackendChanged() { surface.scheduleMediaSync() }
                function onVideoPathChanged() { surface.scheduleMediaSync() }
                function onIsPausedChanged() { surface.syncMediaState() }
                function onQtMultimediaFailedChanged() { surface.scheduleMediaSync() }
            }

            Connections {
                target: imgA
                function onStatusChanged() {
                    if (imgA.status === Image.Ready && !surface.showSlotA) {
                        surface.showSlotA = true
                    }
                }
            }

            Connections {
                target: imgB
                function onStatusChanged() {
                    if (imgB.status === Image.Ready && surface.showSlotA) {
                        surface.showSlotA = false
                    }
                }
            }
        }
    }

    // 1. Primary Niri Backdrop surface (feeds xray-true blurred windows, Overview,
    //    and empty desktop across Noctalia, Caelestia, end4-pC, and We10X).
    Variants {
        model: Quickshell.screens

        PanelWindow {
            required property var modelData
            screen: modelData

            WlrLayershell.layer: WlrLayer.Background
            WlrLayershell.namespace: "solar-wallpaper-bg"
            exclusionMode: ExclusionMode.Ignore

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            color: (root.posterPath.length > 0 || (root.backend === "shader" && root.shaderPath.length > 0 && !root.shaderFailed && !root.anySurfaceSoftwareRhi)) ? "#050810" : "transparent"
            mask: Region {}

            Loader {
                anchors.fill: parent
                sourceComponent: wallpaperLayerBody
            }
        }
    }

    // 2. Companion WlrLayer.Bottom surface enabled only for shells like unpatched end4-pC
    //    whose static wallpaper maps on WlrLayer.Bottom (above Niri's Backdrop).
    Variants {
        model: root.needBottomLayer ? Quickshell.screens : []

        PanelWindow {
            required property var modelData
            screen: modelData

            WlrLayershell.layer: WlrLayer.Bottom
            WlrLayershell.namespace: "solar-wallpaper-bottom"
            exclusionMode: ExclusionMode.Ignore

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            color: (root.posterPath.length > 0 || (root.backend === "shader" && root.shaderPath.length > 0 && !root.shaderFailed && !root.anySurfaceSoftwareRhi)) ? "#050810" : "transparent"
            mask: Region {}

            Loader {
                anchors.fill: parent
                sourceComponent: wallpaperLayerBody
            }
        }
    }
}

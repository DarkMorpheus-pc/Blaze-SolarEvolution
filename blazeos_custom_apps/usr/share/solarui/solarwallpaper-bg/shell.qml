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
    property string videoPath: ""
    property string posterPath: ""
    property int renderWidth: 1920
    property int renderHeight: 1080
    property string currentFramePath: ""
    property string currentFrameSeq: ""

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
                if (st.backend && !root.qtMultimediaFailed) {
                    root.backend = st.backend
                }
                root.isPaused = !!st.paused
                if (st.video_path) root.videoPath = st.video_path
                if (st.poster_path) root.posterPath = st.poster_path
                if (st.width > 0) root.renderWidth = st.width
                if (st.height > 0) root.renderHeight = st.height
                if (!root.currentFramePath && root.posterPath) {
                    root.currentFramePath = root.posterPath
                    root.currentFrameSeq = "0"
                }
            } catch (e) {
            }
        }
    }

    FileView {
        id: framePointer
        path: root.runtimeDir + "/swp_frame.txt"
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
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
            property var dynamicVideoItem: null
            property var dynamicPlayer: null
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
                visible: !surface.dynamicVideoItem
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
                visible: !surface.dynamicVideoItem
            }

            Item {
                id: videoHost
                anchors.fill: parent
                z: 3
                visible: !!surface.dynamicVideoItem
            }

            function loadNextFrame() {
                if (surface.wantQtMultimedia || !root.currentFramePath) return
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
                if (surface.dynamicVideoItem) {
                    try { surface.dynamicVideoItem.destroy() } catch (e) {}
                    surface.dynamicVideoItem = null
                }
                if (surface.dynamicPlayer) {
                    try { surface.dynamicPlayer.destroy() } catch (e) {}
                    surface.dynamicPlayer = null
                }
            }

            function ensureQtMultimedia() {
                if (!surface.wantQtMultimedia) {
                    destroyQtMultimedia()
                    return
                }
                if (surface.dynamicPlayer) {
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
                    surface.dynamicPlayer.source = "file://" + root.videoPath
                    syncMediaState()
                } catch (e) {
                    destroyQtMultimedia()
                    root.signalQtMultimediaFallback()
                }
            }

            Component.onCompleted: {
                const initPath = root.currentFramePath || root.posterPath
                if (initPath) {
                    imgA.source = "file://" + initPath
                }
                ensureQtMultimedia()
            }

            Component.onDestruction: destroyQtMultimedia()

            Connections {
                target: root
                function onCurrentFrameSeqChanged() { surface.loadNextFrame() }
                function onBackendChanged() { surface.ensureQtMultimedia() }
                function onVideoPathChanged() {
                    surface.destroyQtMultimedia()
                    surface.ensureQtMultimedia()
                }
                function onIsPausedChanged() { surface.syncMediaState() }
                function onQtMultimediaFailedChanged() { surface.ensureQtMultimedia() }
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

            color: "#050810"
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

            color: "#050810"
            mask: Region {}

            Loader {
                anchors.fill: parent
                sourceComponent: wallpaperLayerBody
            }
        }
    }
}

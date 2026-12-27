import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// BlazeOS SolarWallpaper Multi-Monitor VA-API Video Transition Surface.
// Driven by atomic JSON state at $XDG_RUNTIME_DIR/solar/swp_transition.json.
// - Reverse (pre-lock): plays on WlrLayer.Overlay, locks onto Frame 0, writes
//   swp_transition_at_rest, and holds cleanly until phase === "done" (after blaze-lock maps).
// - Forward (login / unlock): plays with mask: Region {} pass-through (on WlrLayer.Background
//   when maximized windows cover the outputs so active work is never interrupted), applies
//   cubic ease-out playbackRate deceleration when !baked_ease_out, then fades cleanly onto
//   resting wallpaper at 0% idle CPU/GPU.
ShellRoot {
    id: root

    readonly property string runtimeDir: Quickshell.env("SOLAR_RUNTIME_DIR")
        || ((Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/solar")
    readonly property string statePath: runtimeDir + "/swp_transition.json"
    readonly property string restMarkerPath: runtimeDir + "/swp_transition_at_rest"

    property int ownerPid: 0
    property string direction: "forward" // "forward" | "reverse"
    property string phase: "play"        // "play" | "done" | "abort"
    property string videoPath: ""
    property string startFrame: ""
    property string endFrame: ""
    property bool bakedEaseOut: false
    property bool useBackgroundLayer: false
    property bool holdAtEnd: false
    property bool stateLoaded: false
    property bool playbackDone: false
    property bool exitStarted: false
    property bool restMarkerWritten: false
    property real surfaceOpacity: 1.0

    function fileUrl(path) {
        if (!path || path.length === 0) return ""
        if (path.startsWith("file://")) return path
        return "file://" + encodeURI(path).replace(/#/g, "%23").replace(/\?/g, "%3F")
    }

    function applyStateJson(raw) {
        const trimmed = (raw || "").trim()
        if (trimmed.length === 0) return
        try {
            const st = JSON.parse(trimmed)
            if (typeof st.owner_pid === "number" && st.owner_pid > 1) {
                root.ownerPid = st.owner_pid
            }
            if (st.direction) root.direction = String(st.direction)
            if (st.video_path !== undefined) root.videoPath = String(st.video_path || "")
            if (st.start_frame !== undefined) root.startFrame = String(st.start_frame || "")
            if (st.end_frame !== undefined) root.endFrame = String(st.end_frame || "")
            root.bakedEaseOut = !!st.baked_ease_out
            root.useBackgroundLayer = !!st.use_background_layer
            root.holdAtEnd = !!st.hold_at_end
            const nextPhase = st.phase ? String(st.phase) : "play"
            root.phase = nextPhase
            root.stateLoaded = true
            if (nextPhase === "done" || nextPhase === "abort") {
                root.beginExit(nextPhase === "abort" ? 80 : 120)
            }
        } catch (e) {
        }
    }

    function markPlaybackFinished() {
        if (root.playbackDone) return
        root.playbackDone = true
        if (root.holdAtEnd && root.phase === "play") {
            if (!root.restMarkerWritten) {
                root.restMarkerWritten = true
                restMarkerProc.running = true
            }
            holdTimeoutTimer.start()
        } else {
            root.beginExit(220)
        }
    }

    function beginExit(fadeMs) {
        if (root.exitStarted) return
        root.exitStarted = true
        fadeOutAnim.duration = Math.max(60, fadeMs)
        fadeOutSeq.start()
    }

    SequentialAnimation {
        id: fadeOutSeq
        NumberAnimation {
            id: fadeOutAnim
            target: root
            property: "surfaceOpacity"
            to: 0.0
            duration: 220
            easing.type: Easing.OutCubic
        }
        ScriptAction { script: Qt.quit() }
    }

    Process {
        id: restMarkerProc
        running: false
        command: ["/usr/bin/sh", "-c", ": > \"$1\"", "swp-trans-rest", root.restMarkerPath]
    }

    Process {
        id: ownerCheckProc
        running: false
        command: ["/usr/bin/sh", "-c", "test -d \"/proc/$1\"", "swp-trans-owner", String(root.ownerPid)]
        onExited: (exitCode) => {
            if (exitCode !== 0 && !root.exitStarted) {
                root.beginExit(80)
            }
        }
    }

    Timer {
        id: ownerWatchTimer
        interval: 1200
        repeat: true
        running: root.ownerPid > 1 && !root.exitStarted
        onTriggered: {
            if (!ownerCheckProc.running) {
                ownerCheckProc.running = true
            }
        }
    }

    Timer {
        id: stateSyncTimer
        interval: 80
        repeat: true
        running: !root.exitStarted
        onTriggered: stateView.reload()
    }

    Timer {
        id: holdTimeoutTimer
        interval: 2500
        repeat: false
        running: false
        onTriggered: root.beginExit(100)
    }

    // Hard 6-second safety ceiling guarantees an overlay can never be stranded on screen
    Timer {
        id: hardCeilingTimer
        interval: 6000
        repeat: false
        running: true
        onTriggered: Qt.quit()
    }

    FileView {
        id: stateView
        path: root.statePath
        watchChanges: true
        onFileChanged: reload()
        onLoaded: root.applyStateJson(text())
        onLoadFailed: {
            if (!root.stateLoaded) {
                root.beginExit(60)
            }
        }
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: win
            required property var modelData
            screen: modelData

            WlrLayershell.layer: root.useBackgroundLayer ? WlrLayer.Background : WlrLayer.Overlay
            WlrLayershell.namespace: "solar-wallpaper-transition"
            exclusionMode: ExclusionMode.Ignore

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            color: "transparent"
            // Pass all clicks/gestures through during unlocked forward transitions
            mask: Region {}

            Item {
                id: stage
                anchors.fill: parent
                opacity: root.surfaceOpacity

                readonly property bool rhiKnown: GraphicsInfo.api !== GraphicsInfo.Unknown
                readonly property bool softwareRhi: GraphicsInfo.api === GraphicsInfo.Software
                property var dynamicVideoItem: null
                property var dynamicPlayer: null
                property bool mediaStarted: false
                onRhiKnownChanged: stage.tryStartVideo()
                onSoftwareRhiChanged: {
                    if (softwareRhi && !root.playbackDone) {
                        stage.mediaStarted = true
                        root.markPlaybackFinished()
                    }
                }

                Image {
                    id: startImg
                    anchors.fill: parent
                    source: root.fileUrl(root.startFrame)
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: false
                    smooth: true
                    visible: !root.playbackDone
                }

                Image {
                    id: endImg
                    anchors.fill: parent
                    source: root.fileUrl(root.endFrame)
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: false
                    smooth: true
                    visible: root.playbackDone && root.endFrame.length > 0
                }

                Item {
                    id: videoHost
                    anchors.fill: parent
                    visible: !!stage.dynamicVideoItem && !(root.playbackDone && root.endFrame.length > 0)
                    opacity: (!!stage.dynamicVideoItem && !!stage.dynamicVideoItem.videoReady) ? 1.0 : 0.0
                }

                // Cubic ease-out playbackRate tail deceleration for non-baked videos
                Timer {
                    id: easeOutTimer
                    interval: 33
                    repeat: true
                    running: !root.bakedEaseOut
                        && root.direction === "forward"
                        && !!stage.dynamicPlayer
                        && !root.playbackDone
                        && !root.exitStarted
                    onTriggered: {
                        const mp = stage.dynamicPlayer
                        if (!mp || mp.duration <= 0) return
                        const frac = mp.position / mp.duration
                        if (frac > 0.72) {
                            const tail = Math.min(1.0, Math.max(0.0, (frac - 0.72) / 0.28))
                            mp.playbackRate = Math.max(0.42, 1.0 - 0.58 * tail * tail)
                        } else if (mp.playbackRate !== 1.0) {
                            mp.playbackRate = 1.0
                        }
                    }
                }

                function tryStartVideo() {
                    if (stage.mediaStarted || !root.stateLoaded || root.exitStarted || !stage.rhiKnown) return
                    if (stage.softwareRhi || root.videoPath.length === 0) {
                        stage.mediaStarted = true
                        root.markPlaybackFinished()
                        return
                    }
                    stage.mediaStarted = true
                    try {
                        const item = Qt.createQmlObject(
                            'import QtQuick\n' +
                            'import QtMultimedia\n' +
                            'Item {\n' +
                            '  anchors.fill: parent\n' +
                            '  property alias player: mp\n' +
                            '  property bool videoReady: false\n' +
                            '  signal finished()\n' +
                            '  VideoOutput { id: vo; anchors.fill: parent; fillMode: VideoOutput.PreserveAspectCrop }\n' +
                            '  MediaPlayer {\n' +
                            '    id: mp\n' +
                            '    videoOutput: vo\n' +
                            '    loops: 1\n' +
                            '    onPositionChanged: (pos) => { if (pos > 0 && !videoReady) videoReady = true }\n' +
                            '    onMediaStatusChanged: {\n' +
                            '      if (mediaStatus === MediaPlayer.LoadedMedia || mediaStatus === MediaPlayer.BufferedMedia) { videoReady = true }\n' +
                            '      if (mediaStatus === MediaPlayer.EndOfMedia) { finished() }\n' +
                            '    }\n' +
                            '    onErrorOccurred: (err, errStr) => { finished() }\n' +
                            '  }\n' +
                            '}\n',
                            videoHost,
                            "SolarTransitionVideo"
                        )
                        item.finished.connect(function() { root.markPlaybackFinished() })
                        stage.dynamicVideoItem = item
                        stage.dynamicPlayer = item.player
                        item.player.source = root.fileUrl(root.videoPath)
                        item.player.play()
                    } catch (e) {
                        root.markPlaybackFinished()
                    }
                }

                Component.onCompleted: stage.tryStartVideo()
                Connections {
                    target: root
                    function onStateLoadedChanged() { stage.tryStartVideo() }
                    function onVideoPathChanged() { stage.tryStartVideo() }
                }
            }
        }
    }
}

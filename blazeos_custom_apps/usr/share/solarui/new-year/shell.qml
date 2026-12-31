import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// BlazeOS Annual New Year Tradition — Modular Overlay Shell
// Reads runtime payload from $SOLAR_RUNTIME_DIR/new-year-state.json.
// Default monitorScope === "primary" renders ONLY on the primary/focused monitor;
// monitorScope === "all" synchronizes playback across all connected outputs.
ShellRoot {
    id: root

    readonly property string runtimeDir: Quickshell.env("SOLAR_RUNTIME_DIR")
        || ((Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/solar")
    readonly property string statePath: runtimeDir + "/new-year-state.json"

    property int year: 2027
    property string chapterTitle: "A New Universe Begins."
    property string sceneRelPath: "scenes/Year2027.qml"
    property string monitorScope: "primary" // "primary" | "all"
    property string primaryOutput: ""
    property bool reducedMotion: false
    property bool previewMode: true
    property string perfLogPath: ""
    property double syncStartEpochMs: 0
    property bool stateLoaded: false
    property bool closing: false
    property real masterOpacity: 0.0

    // Frame-time performance telemetry (empirical measurement for VM / Intel UHD / Quadro RTX)
    property var frameDeltasMs: []
    property double lastFrameMs: 0
    property int droppedFrames: 0

    function recordFrameSample(nowMs) {
        if (root.perfLogPath.length === 0) return
        if (root.lastFrameMs > 0) {
            var dt = nowMs - root.lastFrameMs
            if (dt > 0 && dt < 2000) {
                root.frameDeltasMs.push(dt)
                if (dt > 25.0) root.droppedFrames += 1
            }
        }
        root.lastFrameMs = nowMs
    }

    function computePerfJson() {
        var arr = root.frameDeltasMs
        var count = arr.length
        if (count === 0) {
            return JSON.stringify({
                frame_count: 0,
                avg_frame_ms: 0.0,
                p95_frame_ms: 0.0,
                max_frame_ms: 0.0,
                effective_fps: 0.0,
                dropped_frames: 0,
                reduced_motion: root.reducedMotion,
                monitor_scope: root.monitorScope
            })
        }
        var sum = 0.0
        var maxV = 0.0
        for (var i = 0; i < count; i++) {
            sum += arr[i]
            if (arr[i] > maxV) maxV = arr[i]
        }
        var sorted = arr.slice().sort(function(a, b) { return a - b })
        var p95Idx = Math.min(count - 1, Math.floor(count * 0.95))
        var avg = sum / count
        return JSON.stringify({
            frame_count: count,
            avg_frame_ms: avg,
            p95_frame_ms: sorted[p95Idx],
            max_frame_ms: maxV,
            effective_fps: avg > 0.0 ? (1000.0 / avg) : 0.0,
            dropped_frames: root.droppedFrames,
            reduced_motion: root.reducedMotion,
            monitor_scope: root.monitorScope
        })
    }

    function applyStateJson(raw) {
        var trimmed = (raw || "").trim()
        if (trimmed.length === 0) {
            root.stateLoaded = true
            fadeInAnim.start()
            return
        }
        try {
            var st = JSON.parse(trimmed)
            if (typeof st.year === "number") root.year = st.year
            if (st.chapter_title) root.chapterTitle = String(st.chapter_title)
            if (st.scene_rel_path) root.sceneRelPath = String(st.scene_rel_path)
            if (st.monitor_scope) root.monitorScope = String(st.monitor_scope)
            if (st.primary_output !== undefined) root.primaryOutput = String(st.primary_output)
            if (typeof st.reduced_motion === "boolean") root.reducedMotion = st.reduced_motion
            if (typeof st.preview === "boolean") root.previewMode = st.preview
            if (st.perf_log_path !== undefined) root.perfLogPath = String(st.perf_log_path)
            if (typeof st.sync_start_epoch_ms === "number") root.syncStartEpochMs = st.sync_start_epoch_ms
        } catch (e) {
            // Keep safe defaults
        }
        root.stateLoaded = true
        fadeInAnim.start()
    }

    function isPrimaryScreen(screenObj, screenIdx) {
        if (root.primaryOutput.length > 0) {
            var matched = false
            for (var i = 0; i < Quickshell.screens.length; i++) {
                if (Quickshell.screens[i] && Quickshell.screens[i].name === root.primaryOutput) {
                    matched = true
                    break
                }
            }
            if (matched) return Boolean(screenObj && screenObj.name === root.primaryOutput)
        }
        return screenIdx === 0
    }

    function shouldRenderOnScreen(screenObj, screenIdx) {
        if (root.monitorScope === "all") return true
        return root.isPrimaryScreen(screenObj, screenIdx)
    }

    function requestDismiss() {
        if (root.closing) return
        root.closing = true
        fadeOutAnim.start()
    }

    function finalizeExit() {
        if (root.perfLogPath.length > 0) {
            perfWriter.perfPayload = root.computePerfJson()
            perfWriter.running = true
        } else {
            Qt.quit()
        }
    }

    FileView {
        id: stateFile
        path: root.statePath
        onLoaded: root.applyStateJson(stateFile.text())
        onLoadFailed: root.applyStateJson("")
    }

    Process {
        id: perfWriter
        property string perfPayload: ""
        command: ["sh", "-c", "printf '%s\n' \"$1\" > \"$2\"", "sh", perfWriter.perfPayload, root.perfLogPath]
        onExited: Qt.quit()
    }

    NumberAnimation {
        id: fadeInAnim
        target: root
        property: "masterOpacity"
        from: 0.0
        to: 1.0
        duration: root.reducedMotion ? 500 : 1200
        easing.type: Easing.OutCubic
    }

    NumberAnimation {
        id: fadeOutAnim
        target: root
        property: "masterOpacity"
        to: 0.0
        duration: root.reducedMotion ? 350 : 750
        easing.type: Easing.InCubic
        onFinished: root.finalizeExit()
    }

    // Stays open on the finale screen until the user clicks "Yeni bir yıla adım at" or presses Esc.

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: overlayWin
            required property var modelData

            readonly property int screenIdx: Quickshell.screens.indexOf(modelData)
            readonly property bool isPrimaryOnThisScreen: root.isPrimaryScreen(modelData, screenIdx)
            readonly property bool activeOnThisScreen: root.stateLoaded
                && root.shouldRenderOnScreen(modelData, screenIdx)

            screen: modelData
            visible: activeOnThisScreen
            color: "transparent"

            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "solar-new-year"
            WlrLayershell.exclusionMode: ExclusionMode.Ignore
            WlrLayershell.keyboardFocus: (activeOnThisScreen && isPrimaryOnThisScreen)
                ? WlrKeyboardFocus.Exclusive
                : WlrKeyboardFocus.None

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            Item {
                id: hostItem
                anchors.fill: parent
                opacity: root.masterOpacity
                focus: overlayWin.activeOnThisScreen && overlayWin.isPrimaryOnThisScreen

                Keys.onEscapePressed: root.requestDismiss()

                Loader {
                    id: sceneLoader
                    anchors.fill: parent
                    active: overlayWin.activeOnThisScreen

                    function loadConfiguredScene() {
                        if (!overlayWin.activeOnThisScreen) return
                        sceneLoader.setSource(root.sceneRelPath, {
                            "reducedMotion": root.reducedMotion,
                            "chapterTitle": root.chapterTitle,
                            "yearNumber": root.year,
                            "isPrimaryMonitor": overlayWin.isPrimaryOnThisScreen,
                            "syncStartEpochMs": root.syncStartEpochMs
                        })
                    }

                    Component.onCompleted: loadConfiguredScene()
                    onActiveChanged: if (active) loadConfiguredScene()

                    onLoaded: {
                        if (item) {
                            if (item.finished !== undefined) {
                                item.finished.connect(root.requestDismiss)
                            }
                            if (item.frameSampled !== undefined) {
                                item.frameSampled.connect(root.recordFrameSample)
                            }
                        }
                    }
                }
            }
        }
    }
}

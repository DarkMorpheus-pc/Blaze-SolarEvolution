import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// SolarWallpaper Continuous Loop Background Layer (WlrLayer.Background)
// Uses empty mask: Region {} so desktop clicks and compositor gestures pass through cleanly.
ShellRoot {
    id: root

    property string currentFramePath: ""
    property string currentFrameSeq: ""
    property bool showSlotA: true

    FileView {
        id: framePointer
        path: (Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/solar/swp_current.txt"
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

    Timer {
        interval: 38
        running: true
        repeat: true
        onTriggered: framePointer.reload()
    }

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
            // Never intercept pointer clicks on desktop
            mask: Region {}

            Image {
                id: imgA
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: true
                z: root.showSlotA ? 2 : 1
            }

            Image {
                id: imgB
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: true
                z: root.showSlotA ? 1 : 2
            }

            function loadNextFrame() {
                if (!root.currentFramePath) return
                // Append sequence query so Qt6 Image always decodes the fresh tmpfs frame
                const url = "file://" + root.currentFramePath + "?v=" + root.currentFrameSeq
                if (root.showSlotA) {
                    imgB.source = url
                } else {
                    imgA.source = url
                }
            }

            Component.onCompleted: {
                if (root.currentFramePath) {
                    imgA.source = "file://" + root.currentFramePath + "?v=" + root.currentFrameSeq
                }
            }

            Connections {
                target: root
                function onCurrentFrameSeqChanged() {
                    loadNextFrame()
                }
            }

            Connections {
                target: imgA
                function onStatusChanged() {
                    if (imgA.status === Image.Ready && !root.showSlotA) {
                        root.showSlotA = true
                    }
                }
            }

            Connections {
                target: imgB
                function onStatusChanged() {
                    if (imgB.status === Image.Ready && root.showSlotA) {
                        root.showSlotA = false
                    }
                }
            }
        }
    }
}

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// SolarWallpaper Continuous Loop Background Layer (WlrLayer.Background + optional
// WlrLayer.Bottom companion for shells like end4-pC whose static backdrop maps on Bottom).
// Uses empty mask: Region {} so desktop clicks and compositor gestures pass through cleanly.
ShellRoot {
    id: root

    property string currentFramePath: ""
    property string currentFrameSeq: ""
    property bool showSlotA: true
    readonly property bool needBottomLayer: Quickshell.env("SOLAR_WP_NEED_BOTTOM_LAYER") === "1"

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
        interval: 40
        running: true
        repeat: true
        onTriggered: framePointer.reload()
    }

    // 1. Primary Niri Backdrop surface (feeds xray-true blurred windows, Overview,
    //    and empty desktop across Noctalia, Caelestia, and We10X).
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

    // 2. Companion WlrLayer.Bottom surface enabled only for shells like end4-pC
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

            property bool botShowA: true

            Image {
                id: botA
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: true
                z: parent.botShowA ? 2 : 1
            }

            Image {
                id: botB
                anchors.fill: parent
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: false
                smooth: true
                mipmap: true
                z: parent.botShowA ? 1 : 2
            }

            function loadBotFrame() {
                if (!root.currentFramePath) return
                const url = "file://" + root.currentFramePath + "?v=" + root.currentFrameSeq
                if (botShowA) {
                    botB.source = url
                } else {
                    botA.source = url
                }
            }

            Component.onCompleted: {
                if (root.currentFramePath) {
                    botA.source = "file://" + root.currentFramePath + "?v=" + root.currentFrameSeq
                }
            }

            Connections {
                target: root
                function onCurrentFrameSeqChanged() {
                    loadBotFrame()
                }
            }

            Connections {
                target: botA
                function onStatusChanged() {
                    if (botA.status === Image.Ready && !botShowA) {
                        botShowA = true
                    }
                }
            }

            Connections {
                target: botB
                function onStatusChanged() {
                    if (botB.status === Image.Ready && botShowA) {
                        botShowA = false
                    }
                }
            }
        }
    }
}

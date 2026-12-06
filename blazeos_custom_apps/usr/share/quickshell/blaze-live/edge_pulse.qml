// ==============================================================================
// Blaze AI Motion — Standalone One-Shot Material You Edge Aurora Pulse
// Invoked by `solar-shell live --edge-pulse` when opening Blaze AI Motion
// while Live Companion is not already running. 100% click-through & self-exiting.
// ==============================================================================
import QtQuick
import Quickshell
import Quickshell.Wayland

ShellRoot {
    id: pulseRoot

    readonly property string targetOutput: Quickshell.env("BLAZE_AURORA_OUTPUT") || ""
    readonly property color pCol: Quickshell.env("BLAZE_AURORA_PRIMARY") || "#80d4ff"
    readonly property color sCol: Quickshell.env("BLAZE_AURORA_SECONDARY") || "#a78bfa"
    readonly property color tCol: Quickshell.env("BLAZE_AURORA_TERTIARY") || "#f472b6"
    readonly property color cCol: Quickshell.env("BLAZE_AURORA_CONTAINER") || "#38bdf8"

    Timer {
        id: safetyExitTimer
        interval: 2100
        running: true
        repeat: false
        onTriggered: Qt.quit()
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: pulseWin
            required property var modelData
            screen: modelData

            readonly property bool isTarget:
                pulseRoot.targetOutput === ""
                    ? (Quickshell.screens.length > 0 && Quickshell.screens[0].name === modelData.name)
                    : (modelData.name === pulseRoot.targetOutput)

            visible: isTarget
            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }
            color: "transparent"
            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "blaze-live-aurora-pulse"
            WlrLayershell.exclusionMode: ExclusionMode.Ignore
            WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
            mask: Region {}

            EdgeAurora {
                id: edgeAurora
                primaryColor: pulseRoot.pCol
                secondaryColor: pulseRoot.sCol
                tertiaryColor: pulseRoot.tCol
                containerColor: pulseRoot.cCol
                onFinished: Qt.quit()
            }

            Component.onCompleted: {
                if (isTarget) {
                    edgeAurora.trigger(pulseRoot.pCol, pulseRoot.sCol, pulseRoot.tCol, pulseRoot.cCol)
                }
            }
        }
    }
}

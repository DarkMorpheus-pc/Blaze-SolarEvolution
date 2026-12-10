// ==============================================================================
// Blaze FireBond — Solar Flare Magnetic Bridge (Quickshell WlrLayer.Overlay)
// ==============================================================================
// - Custom Material You kinetic plasma bridge animation for encrypted device
//   transfers, pairing verification, and FireSync SharePlay sessions.
// - Strictly 100% click-through (`mask: Region {}`) per Wayland input hygiene.
// - Auto-exits cleanly after transfer completion shockwave or inactivity timeout.
// ==============================================================================
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

ShellRoot {
    id: fbRoot

    readonly property string statePath: Quickshell.env("BLAZE_FIREBOND_STATE") || ""
    readonly property color pCol: Quickshell.env("BLAZE_AURORA_PRIMARY") || "#38bdf8"
    readonly property color sCol: Quickshell.env("BLAZE_AURORA_SECONDARY") || "#f97316"
    readonly property color tCol: Quickshell.env("BLAZE_AURORA_TERTIARY") || "#a855f7"

    property string phase: "transfer"
    property string peerName: "Paired Device"
    property string itemTitle: "FireBond"
    property real progress: 0.0
    property real speedMbps: 0.0
    property string transportLabel: "Wi-Fi LAN"
    property string cipherLabel: "X25519 + ChaCha20-Poly1305"
    property real pulsePhase: 0.0
    property real completionBurst: 0.0

    NumberAnimation on pulsePhase {
        from: 0.0
        to: 1.0
        duration: 1800
        loops: Animation.Infinite
        running: true
    }

    FileView {
        id: stateFile
        path: fbRoot.statePath
        watchChanges: true
        onLoaded: fbRoot.applyStateText(text())
        onFileChanged: reload()
    }

    function applyStateText(raw) {
        if (!raw || raw.trim() === "") return;
        try {
            var d = JSON.parse(raw);
            if (d.phase) fbRoot.phase = d.phase;
            if (d.peer_name) fbRoot.peerName = d.peer_name;
            if (d.title) fbRoot.itemTitle = d.title;
            if (typeof d.progress === "number") fbRoot.progress = Math.max(0.0, Math.min(1.0, d.progress));
            if (typeof d.speed_mbps === "number") fbRoot.speedMbps = d.speed_mbps;
            if (d.transport) fbRoot.transportLabel = d.transport;
            if (d.cipher) fbRoot.cipherLabel = d.cipher;
            idleQuitTimer.restart();
            if (fbRoot.phase === "done" || fbRoot.phase === "sync") {
                burstAnim.restart();
                finishExitTimer.restart();
            }
        } catch (e) {}
    }

    NumberAnimation {
        id: burstAnim
        target: fbRoot
        property: "completionBurst"
        from: 0.0
        to: 1.0
        duration: 950
        easing.type: Easing.OutCubic
    }

    Timer {
        id: finishExitTimer
        interval: 1900
        repeat: false
        onTriggered: Qt.quit()
    }

    Timer {
        id: idleQuitTimer
        interval: 15000
        running: true
        repeat: false
        onTriggered: Qt.quit()
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: overlayWin
            required property var modelData
            screen: modelData
            visible: Quickshell.screens.length > 0 && Quickshell.screens[0].name === modelData.name

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }
            color: "transparent"
            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "blaze-firebond-bridge"
            WlrLayershell.exclusionMode: ExclusionMode.Ignore
            WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
            // Strictly non-blocking click-through input mask
            mask: Region {}

            // Top Solar Flare Magnetic Wave Canvas
            Canvas {
                id: flareCanvas
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                height: 220

                property real animTick: fbRoot.pulsePhase
                property real progTick: fbRoot.progress
                property real burstTick: fbRoot.completionBurst
                onAnimTickChanged: requestPaint()
                onProgTickChanged: requestPaint()
                onBurstTickChanged: requestPaint()

                onPaint: {
                    var ctx = getContext("2d");
                    ctx.clearRect(0, 0, width, height);
                    var cx = width * 0.5;

                    // Dual magnetic plasma arcs converging from top bezel
                    var spread = 240 + Math.sin(fbRoot.pulsePhase * Math.PI * 2.0) * 32;
                    var grad = ctx.createRadialGradient(cx, 0, 12, cx, 0, spread);
                    grad.addColorStop(0.0, Qt.rgba(fbRoot.sCol.r, fbRoot.sCol.g, fbRoot.sCol.b, 0.52));
                    grad.addColorStop(0.45, Qt.rgba(fbRoot.pCol.r, fbRoot.pCol.g, fbRoot.pCol.b, 0.28));
                    grad.addColorStop(1.0, "transparent");
                    ctx.fillStyle = grad;
                    ctx.beginPath();
                    ctx.arc(cx, 0, spread, 0, Math.PI);
                    ctx.fill();

                    // Completion shockwave ring
                    if (fbRoot.completionBurst > 0.01 && fbRoot.completionBurst < 0.99) {
                        var r = 60 + fbRoot.completionBurst * 360;
                        var alpha = (1.0 - fbRoot.completionBurst) * 0.65;
                        ctx.strokeStyle = Qt.rgba(fbRoot.pCol.r, fbRoot.pCol.g, fbRoot.pCol.b, alpha);
                        ctx.lineWidth = 3.0 * (1.0 - fbRoot.completionBurst * 0.6);
                        ctx.beginPath();
                        ctx.arc(cx, 38, r, 0, Math.PI * 2.0);
                        ctx.stroke();
                    }
                }
            }

            // Floating Material You Glass Status Pill
            Rectangle {
                id: pill
                anchors.top: parent.top
                anchors.topMargin: 22
                anchors.horizontalCenter: parent.horizontalCenter
                width: 390
                height: 82
                radius: 24
                color: Qt.rgba(0.07, 0.08, 0.12, 0.88)
                border.width: 1.5
                border.color: Qt.rgba(fbRoot.pCol.r, fbRoot.pCol.g, fbRoot.pCol.b, 0.65)

                Row {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 14

                    // Kinetic progress ring
                    Item {
                        width: 50
                        height: 50
                        anchors.verticalCenter: parent.verticalCenter

                        Canvas {
                            anchors.fill: parent
                            property real p: fbRoot.progress
                            onPChanged: requestPaint()
                            onPaint: {
                                var ctx = getContext("2d");
                                ctx.clearRect(0, 0, width, height);
                                var r = 20;
                                ctx.lineWidth = 4;
                                ctx.strokeStyle = "rgba(255,255,255,0.14)";
                                ctx.beginPath();
                                ctx.arc(25, 25, r, 0, Math.PI * 2);
                                ctx.stroke();

                                ctx.strokeStyle = fbRoot.phase === "done" ? "#4ade80" : fbRoot.sCol;
                                ctx.beginPath();
                                ctx.arc(25, 25, r, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * fbRoot.progress);
                                ctx.stroke();
                            }
                        }

                        Text {
                            anchors.centerIn: parent
                            text: fbRoot.phase === "done" ? "OK" : Math.round(fbRoot.progress * 100) + "%"
                            color: "#f8fafc"
                            font.pixelSize: 12
                            font.bold: true
                        }
                    }

                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 70
                        spacing: 3

                        Text {
                            text: "FireBond  •  " + fbRoot.peerName
                            color: "#f8fafc"
                            font.pixelSize: 13
                            font.bold: true
                            elide: Text.ElideRight
                            width: parent.width
                        }

                        Text {
                            text: fbRoot.itemTitle
                            color: "#cbd5e1"
                            font.pixelSize: 12
                            elide: Text.ElideRight
                            width: parent.width
                        }

                        Text {
                            text: fbRoot.transportLabel + "  •  " + fbRoot.cipherLabel + (fbRoot.speedMbps > 0.05 ? ("  •  " + fbRoot.speedMbps.toFixed(1) + " MB/s") : "")
                            color: "#7dd3fc"
                            font.pixelSize: 10
                            elide: Text.ElideRight
                            width: parent.width
                        }
                    }
                }
            }
        }
    }
}

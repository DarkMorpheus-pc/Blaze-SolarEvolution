// ==============================================================================
// Blaze Live Companion — Independent Click-Through Visual AI Cursor Overlay
// ==============================================================================
// - Always `enabled: false` and NEVER included in Wayland `mask: Region`.
// - Smoothly animates an independent pointer + Unslop action pill so the user sees
//   exactly where the AI is pointing, reading, or preparing to click/paste.
// - Enforces integer-only font.pixelSize / border.width & Text.PlainText.
// ==============================================================================
import QtQuick

Item {
    id: cursorRoot

    property bool active: false
    property real normX: 0.5
    property real normY: 0.5
    property string cursorMode: "move"
    property string labelText: ""
    property string actorName: "Stolas"
    property color surfaceColor: "#19191c"
    property color borderColor: "#26ffffff"
    property color textColor: "#ededed"
    property color mutedColor: "#a1a1a6"
    property color accentColor: "#e4e4e7"

    anchors.fill: parent
    visible: active
    enabled: false
    z: 22

    function showAt(nx, ny, mode, label, durationMs) {
        normX = Math.max(0.01, Math.min(0.99, nx))
        normY = Math.max(0.01, Math.min(0.99, ny))
        cursorMode = String(mode || "move")
        labelText = String(label || "").trim()
        hideTimer.interval = Math.max(2000, Math.min(18000, durationMs || 12000))
        active = true
        hideTimer.restart()
        if (cursorMode === "click" || cursorMode === "paste") {
            clickRipple.restart()
        }
    }

    function hideCursor() {
        hideTimer.stop()
        active = false
    }

    Timer {
        id: hideTimer
        interval: 12000
        repeat: false
        onTriggered: cursorRoot.active = false
    }

    readonly property real targetPx: Math.max(4, Math.min(width - 28, normX * width))
    readonly property real targetPy: Math.max(4, Math.min(height - 28, normY * height))

    Item {
        id: pointerAnchor
        x: cursorRoot.targetPx
        y: cursorRoot.targetPy
        width: 26
        height: 26

        Behavior on x {
            SpringAnimation { spring: 4.5; damping: 0.42; mass: 0.8 }
        }
        Behavior on y {
            SpringAnimation { spring: 4.5; damping: 0.42; mass: 0.8 }
        }

        // Click / paste confirmation ripple around tip (0, 0)
        Rectangle {
            id: rippleCircle
            x: -width * 0.5
            y: -height * 0.5
            width: 8
            height: 8
            radius: width * 0.5
            color: "transparent"
            border.width: 1
            border.color: cursorRoot.accentColor
            opacity: 0.0

            ParallelAnimation {
                id: clickRipple
                NumberAnimation {
                    target: rippleCircle
                    property: "width"
                    from: 8
                    to: 42
                    duration: 420
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: rippleCircle
                    property: "height"
                    from: 8
                    to: 42
                    duration: 420
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: rippleCircle
                    property: "opacity"
                    from: 0.90
                    to: 0.0
                    duration: 420
                    easing.type: Easing.OutQuad
                }
            }
        }

        // Crisp independent vector arrow cursor (distinct from user's OS mouse cursor)
        Canvas {
            id: cursorGlyph
            width: 26
            height: 26
            antialiasing: true
            onPaint: {
                var ctx = getContext("2d")
                ctx.reset()
                ctx.beginPath()
                ctx.moveTo(1.5, 1.5)
                ctx.lineTo(1.5, 20.5)
                ctx.lineTo(6.8, 15.6)
                ctx.lineTo(10.6, 23.0)
                ctx.lineTo(13.6, 21.5)
                ctx.lineTo(9.8, 14.0)
                ctx.lineTo(17.2, 13.8)
                ctx.closePath()
                ctx.fillStyle = "#18181b"
                ctx.fill()
                ctx.lineWidth = 2.0
                ctx.lineJoin = "round"
                ctx.strokeStyle = "#f4f4f5"
                ctx.stroke()
            }
        }

        // Quiet Unslop AI actor tag beside pointer tip (auto-flips near right edge)
        Rectangle {
            readonly property bool flipLeft: cursorRoot.targetPx > cursorRoot.width * 0.72
            x: flipLeft ? -(width + 8) : 20
            y: 16
            radius: 8
            color: cursorRoot.surfaceColor
            border.width: 1
            border.color: cursorRoot.borderColor
            width: Math.min(220, tagRow.implicitWidth + 14)
            height: 22

            Row {
                id: tagRow
                anchors.centerIn: parent
                spacing: 5

                Rectangle {
                    width: 6
                    height: 6
                    radius: 3
                    anchors.verticalCenter: parent.verticalCenter
                    color: cursorRoot.cursorMode === "paste"
                        ? "#4cc38a"
                        : cursorRoot.accentColor
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: cursorRoot.labelText.length > 0
                        ? (cursorRoot.actorName + " · " + cursorRoot.labelText)
                        : cursorRoot.actorName
                    textFormat: Text.PlainText
                    color: cursorRoot.textColor
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                    width: Math.min(194, implicitWidth)
                }
            }
        }
    }
}

// ==============================================================================
// Blaze Live Companion — Click-Through Visual Target Pointer (`point_at`)
// Pulsing Material You concentric target ring + frosted dark pill callout.
// Always `enabled: false` and NEVER included in Wayland input mask: Region.
// ==============================================================================
import QtQuick

Item {
    id: pointerRoot

    property bool active: false
    property real normX: 0.5
    property real normY: 0.5
    property string labelText: ""
    property color ringColor: "#80d4ff"
    property color secondaryColor: "#f472b6"

    anchors.fill: parent
    visible: active
    enabled: false
    z: 15

    function showAt(nx, ny, text, durationMs) {
        normX = Math.max(0.02, Math.min(0.98, nx))
        normY = Math.max(0.02, Math.min(0.98, ny))
        labelText = String(text || "").trim()
        hideTimer.interval = Math.max(1500, Math.min(12000, durationMs || 5500))
        active = true
        pulseAnim.restart()
        hideTimer.restart()
    }

    function clear() {
        hideTimer.stop()
        pulseAnim.stop()
        active = false
    }

    Timer {
        id: hideTimer
        interval: 5500
        repeat: false
        onTriggered: pointerRoot.active = false
    }

    readonly property real px: normX * width
    readonly property real py: normY * height

    Item {
        id: targetAnchor
        x: pointerRoot.px
        y: pointerRoot.py
        width: 1
        height: 1

        // Expanding outer ripple ring
        Rectangle {
            id: rippleRing
            anchors.centerIn: parent
            width: 34
            height: 34
            radius: width * 0.5
            color: "transparent"
            border.width: 2
            border.color: pointerRoot.ringColor
            opacity: 0.9

            ParallelAnimation {
                id: pulseAnim
                running: pointerRoot.active
                loops: Animation.Infinite
                NumberAnimation {
                    target: rippleRing
                    property: "width"
                    from: 24
                    to: 78
                    duration: 1150
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: rippleRing
                    property: "height"
                    from: 24
                    to: 78
                    duration: 1150
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: rippleRing
                    property: "opacity"
                    from: 0.92
                    to: 0.0
                    duration: 1150
                    easing.type: Easing.OutQuad
                }
            }
        }

        // Inner crisp luminous ring
        Rectangle {
            anchors.centerIn: parent
            width: 30
            height: 30
            radius: 15
            color: Qt.rgba(pointerRoot.ringColor.r, pointerRoot.ringColor.g, pointerRoot.ringColor.b, 0.16)
            border.width: 2
            border.color: pointerRoot.ringColor
        }

        // Center dot
        Rectangle {
            anchors.centerIn: parent
            width: 8
            height: 8
            radius: 4
            color: pointerRoot.secondaryColor
        }

        // Sleek callout pill automatically flipping left/right so it never clips screen edges
        Rectangle {
            visible: pointerRoot.labelText.length > 0
            readonly property bool flipLeft: pointerRoot.px > pointerRoot.width * 0.68
            x: flipLeft ? -(width + 24) : 24
            y: -height * 0.5
            width: Math.min(260, pillLabel.implicitWidth + 24)
            height: pillLabel.implicitHeight + 14
            radius: 12
            color: "#eb11151d"
            border.width: 1
            border.color: Qt.rgba(pointerRoot.ringColor.r, pointerRoot.ringColor.g, pointerRoot.ringColor.b, 0.72)

            Text {
                id: pillLabel
                anchors.centerIn: parent
                width: Math.min(236, implicitWidth)
                text: pointerRoot.labelText
                textFormat: Text.PlainText
                color: "#f8fafc"
                font.pixelSize: 13
                font.weight: Font.DemiBold
                wrapMode: Text.Wrap
            }
        }
    }
}

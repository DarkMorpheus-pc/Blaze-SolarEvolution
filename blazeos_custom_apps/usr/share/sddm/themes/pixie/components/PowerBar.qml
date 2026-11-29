/**
 * Pixie SDDM - PowerBar Component
 * Author: xCaptaiN09
 */
import QtQuick
import QtQuick.Controls

Row {
    id: powerBarRoot
    spacing: 20
    height: 30

    readonly property bool isTurkish: Qt.locale().name.toLowerCase().indexOf("tr") === 0
    property color textColor: "white"
    property string fontFamily: ""

    function trEn(trText, enText) {
        return isTurkish ? trText : enText;
    }

    FontLoader { id: iconFont; source: "../assets/fonts/MaterialDesignIcons.ttf" }

    // Battery (With forced live updates)
    Row {
        id: batteryRow
        spacing: 5
        visible: typeof battery !== "undefined" && typeof battery.percent !== "undefined"
        anchors.verticalCenter: parent.verticalCenter

        Text {
            id: batteryText
            text: (typeof battery !== "undefined" ? battery.percent : "0") + "%"
            color: textColor
            font.pixelSize: 14
            font.weight: Font.Medium
            anchors.verticalCenter: parent.verticalCenter
        }
        Text {
            id: batteryIcon
            text: (typeof battery !== "undefined" && battery.charging) ? "󱐋" : "󰁹"
            color: textColor
            font.pixelSize: 18
            font.family: iconFont.name
            anchors.verticalCenter: parent.verticalCenter
        }

        // Bulletproof Live Update: SDDM sometimes fails to emit battery signals,
        // so we force a check every 5 seconds.
        Timer {
            interval: 5000
            running: typeof battery !== "undefined" && battery.present
            repeat: true
            onTriggered: {
                batteryText.text = battery.percent + "%"
                batteryIcon.text = battery.charging ? "󱐋" : "󰁹"
            }
        }
    }

    // Keyboard Layout
    Text {
        text: (typeof keyboard !== "undefined" && keyboard.layouts[keyboard.currentLayout]) ? keyboard.layouts[keyboard.currentLayout].shortName : "US"
        color: textColor
        font.pixelSize: 14
        font.capitalization: Font.AllUppercase
        visible: typeof keyboard !== "undefined" && keyboard.layouts.length > 1
        anchors.verticalCenter: parent.verticalCenter
        Accessible.name: powerBarRoot.trEn("Klavye düzeni", "Keyboard layout")
        ToolTip.visible: kbdMouseArea.containsMouse
        ToolTip.delay: 250
        ToolTip.text: powerBarRoot.trEn("Klavye düzeni", "Keyboard layout")

        MouseArea {
            id: kbdMouseArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: {
                keyboard.currentLayout = (keyboard.currentLayout + 1) % keyboard.layouts.length
            }
        }
    }

    // Suspend
    Text {
        text: "󰤄"
        color: textColor
        font.pixelSize: 20
        font.family: iconFont.name
        anchors.verticalCenter: parent.verticalCenter
        Accessible.name: powerBarRoot.trEn("Uyku", "Sleep")
        ToolTip.visible: suspendMouseArea.containsMouse
        ToolTip.delay: 250
        ToolTip.text: powerBarRoot.trEn("Uyku", "Sleep")

        MouseArea {
            id: suspendMouseArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: sddm.suspend()
        }
    }

    // Restart
    Text {
        text: "󰑐"
        color: textColor
        font.pixelSize: 20
        font.family: iconFont.name
        anchors.verticalCenter: parent.verticalCenter
        Accessible.name: powerBarRoot.trEn("Yeniden Başlat", "Restart")
        ToolTip.visible: restartMouseArea.containsMouse
        ToolTip.delay: 250
        ToolTip.text: powerBarRoot.trEn("Yeniden Başlat", "Restart")

        MouseArea {
            id: restartMouseArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: sddm.reboot()
        }
    }

    // Shutdown
    Text {
        text: "󰐥"
        color: textColor
        font.pixelSize: 20
        font.family: iconFont.name
        anchors.verticalCenter: parent.verticalCenter
        Accessible.name: powerBarRoot.trEn("Kapat", "Shut Down")
        ToolTip.visible: shutdownMouseArea.containsMouse
        ToolTip.delay: 250
        ToolTip.text: powerBarRoot.trEn("Kapat", "Shut Down")

        MouseArea {
            id: shutdownMouseArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: sddm.powerOff()
        }
    }
}

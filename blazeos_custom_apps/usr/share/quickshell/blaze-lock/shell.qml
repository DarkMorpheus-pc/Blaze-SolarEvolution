pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Effects
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Services.Pam

ShellRoot {
    id: root

    property string wallpaperPath: Quickshell.env("SOLAR_LOCK_WALLPAPER") || ""
    property bool blurEnabled: Quickshell.env("SOLAR_LOCK_BLUR") !== "0"
    property bool aodEnabled: Quickshell.env("SOLAR_LOCK_AOD") === "1"
    property string accentHex: Quickshell.env("SOLAR_LOCK_ACCENT") || "#38bdf8"
    property bool fingerEnabled: Quickshell.env("SOLAR_LOCK_FPRINT") !== "0"
    property string clockStyle: normalizeClockStyle(Quickshell.env("SOLAR_LOCK_CLOCK_STYLE") || "classic")
    property bool use24HourClock: Quickshell.env("SOLAR_LOCK_CLOCK_24H") !== "0"
    property string customClockFont: Quickshell.env("SOLAR_LOCK_CUSTOM_FONT") || ""
    property string passwordBuffer: ""
    property bool authInProgress: false
    property string statusMessage: ""
    property bool isErrorState: false
    property date currentTime: new Date()
    readonly property bool isTurkish: Qt.locale().name.toLowerCase().indexOf("tr") === 0

    function normalizeClockStyle(raw) {
        const s = (raw || "classic").toString().trim().toLowerCase();
        if (s === "dynamic" || s === "small" || s === "overlap" || s === "inflate" || s === "puff" || s === "liquid" || s === "frosted")
            return s;
        return "classic";
    }

    readonly property string stateBaseDir: {
        const xdg = (Quickshell.env("XDG_STATE_HOME") || "").trim();
        if (xdg.length > 0)
            return xdg + "/solar";
        return (Quickshell.env("HOME") || "") + "/.local/state/solar";
    }

    readonly property string clockHoursText: {
        let h = root.currentTime.getHours();
        if (!root.use24HourClock) {
            h = h % 12;
            if (h === 0)
                h = 12;
        }
        return h < 10 ? ("0" + h) : ("" + h);
    }
    readonly property string clockMinutesText: {
        const m = root.currentTime.getMinutes();
        return m < 10 ? ("0" + m) : ("" + m);
    }
    readonly property string clockAmPmText: {
        if (root.use24HourClock)
            return "";
        const h = root.currentTime.getHours();
        return h >= 12 ? (root.isTurkish ? "ÖS" : "PM") : (root.isTurkish ? "ÖÖ" : "AM");
    }

    FileView {
        id: wpStampView
        path: root.stateBaseDir + "/current_wallpaper.txt"
        onLoaded: {
            if (!root.wallpaperPath) {
                const candidate = text().trim();
                if (candidate.length > 0)
                    root.wallpaperPath = candidate;
            }
        }
    }

    FileView {
        id: clockStateView
        path: root.stateBaseDir + "/lock_clock.json"
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            try {
                const parsed = JSON.parse(text());
                if (parsed && typeof parsed === "object") {
                    if (typeof parsed.style === "string")
                        root.clockStyle = root.normalizeClockStyle(parsed.style);
                    if (typeof parsed.use24h === "boolean")
                        root.use24HourClock = parsed.use24h;
                    if (typeof parsed.customFont === "string")
                        root.customClockFont = parsed.customFont.trim();
                }
            } catch (e) {
                // Keep env/default clock style on corrupt/partial JSON
            }
        }
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        onTriggered: root.currentTime = new Date()
    }

    Timer {
        id: quitTimer
        interval: 120
        repeat: false
        onTriggered: Qt.quit()
    }

    Process {
        id: lockedHintProc
    }

    PamContext {
        id: pamCtx
        config: "login"

        onPamMessage: {
            if (message && message.length > 0 && !message.toLowerCase().includes("password")) {
                root.statusMessage = message;
            }
            if (this.responseRequired) {
                this.respond(root.passwordBuffer);
                root.passwordBuffer = "";
            }
        }

        onCompleted: result => {
            root.authInProgress = false;
            if (result === PamResult.Success) {
                root.isErrorState = false;
                root.statusMessage = "";
                sessionLock.locked = false;
                quitTimer.restart();
            } else {
                root.passwordBuffer = "";
                root.isErrorState = true;
                if (result === PamResult.MaxTries) {
                    root.statusMessage = "Çok fazla başarısız deneme";
                } else {
                    root.statusMessage = "Hatalı parola — tekrar deneyin";
                }
            }
        }
    }

    function submitPassword() {
        if (authInProgress || !sessionLock.secure)
            return;
        root.isErrorState = false;
        root.statusMessage = "Doğrulanıyor...";
        root.authInProgress = true;
        pamCtx.start();
    }

    WlSessionLock {
        id: sessionLock
        locked: true

        onSecureChanged: {
            lockedHintProc.exec([
                "busctl",
                "--system",
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
                "SetLockedHint",
                "b",
                sessionLock.secure ? "true" : "false"
            ]);
            if (sessionLock.secure) {
                root.passwordBuffer = "";
                root.isErrorState = false;
                root.statusMessage = "";
            }
        }

        WlSessionLockSurface {
            id: surface
            color: "#080b12"

            Rectangle {
                id: fallbackBgGradient
                anchors.fill: parent
                gradient: Gradient {
                    GradientStop { position: 0.0; color: "#0b1220" }
                    GradientStop { position: 0.5; color: "#0d1628" }
                    GradientStop { position: 1.0; color: "#070a10" }
                }
            }

            Item {
                id: wallpaperContainer
                anchors.fill: parent
                visible: root.wallpaperPath.length > 0

                Image {
                    id: bgImg
                    anchors.fill: parent
                    source: root.wallpaperPath.startsWith("/") ? ("file://" + root.wallpaperPath) : root.wallpaperPath
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: true
                    smooth: true
                }

                MultiEffect {
                    anchors.fill: parent
                    source: bgImg
                    visible: root.blurEnabled && bgImg.status === Image.Ready
                    autoPaddingEnabled: false
                    blurEnabled: true
                    blur: 0.72
                    blurMax: 36
                    blurMultiplier: 1.0
                }
            }

            Rectangle {
                anchors.fill: parent
                color: root.aodEnabled ? "#B805070C" : "#7A080C14"
            }

            ColumnLayout {
                anchors.centerIn: parent
                width: Math.min(parent.width - 64, 420)
                spacing: 22

                ColumnLayout {
                    Layout.alignment: Qt.AlignHCenter
                    spacing: root.clockStyle === "classic" ? 4 : 10

                    Loader {
                        id: pixelClockLoader
                        Layout.alignment: Qt.AlignHCenter
                        active: root.clockStyle !== "classic"
                        visible: active && status === Loader.Ready
                        source: "file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml"
                        onLoaded: {
                            if (!item) return;
                            item.clockStyle = Qt.binding(() => root.clockStyle);
                            item.hoursText = Qt.binding(() => root.clockHoursText);
                            item.minutesText = Qt.binding(() => root.clockMinutesText);
                            item.amPmText = Qt.binding(() => root.clockAmPmText);
                            item.accentColor = Qt.binding(() => root.accentHex);
                            item.aodMode = Qt.binding(() => root.aodEnabled);
                            item.customFontPath = Qt.binding(() => root.customClockFont);
                            item.backdropSourceItem = Qt.binding(() => (root.wallpaperPath.length > 0 && bgImg.status === Image.Ready) ? bgImg : fallbackBgGradient);
                            item.pixelScale = Qt.binding(() => root.clockStyle === "small" ? 0.96 : ((root.clockStyle === "liquid" || root.clockStyle === "frosted") ? 0.92 : 0.78));
                        }
                    }

                    Text {
                        Layout.alignment: Qt.AlignHCenter
                        visible: root.clockStyle === "classic" || pixelClockLoader.status !== Loader.Ready
                        text: root.use24HourClock
                            ? (root.clockHoursText + ":" + root.clockMinutesText)
                            : (root.clockHoursText + ":" + root.clockMinutesText + " " + root.clockAmPmText)
                        color: "#F8FAFC"
                        font.pixelSize: 76
                        font.weight: Font.DemiBold
                        font.letterSpacing: -2
                        renderType: Text.CurveRendering
                        antialiasing: true
                    }

                    Text {
                        Layout.alignment: Qt.AlignHCenter
                        text: Qt.formatDate(root.currentTime, "d MMMM yyyy · dddd")
                        color: "#CBD5E1"
                        font.pixelSize: 16
                        font.weight: Font.Medium
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: authCol.implicitHeight + 44
                    radius: 24
                    color: "#D90F172A"
                    border.width: 1
                    border.color: root.isErrorState ? "#88F87171" : "#26FFFFFF"

                    ColumnLayout {
                        id: authCol
                        anchors {
                            left: parent.left
                            right: parent.right
                            top: parent.top
                            margins: 22
                        }
                        spacing: 14

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12

                            Rectangle {
                                width: 42
                                height: 42
                                radius: 21
                                color: "#2238BDF8"
                                border.width: 1
                                border.color: root.accentHex

                                Text {
                                    anchors.centerIn: parent
                                    text: (Quickshell.env("USER") || "B").slice(0, 1).toUpperCase()
                                    color: "#F8FAFC"
                                    font.pixelSize: 17
                                    font.weight: Font.Bold
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2

                                Text {
                                    text: Quickshell.env("USER") || "BlazeOS Kullanıcısı"
                                    color: "#F8FAFC"
                                    font.pixelSize: 16
                                    font.weight: Font.DemiBold
                                }

                                Text {
                                    text: root.fingerEnabled
                                        ? "Oturum kilitli · Parola veya parmak izi"
                                        : "Oturum kilitli · Parolanızı girin"
                                    color: "#94A3B8"
                                    font.pixelSize: 12
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10

                            Rectangle {
                                Layout.fillWidth: true
                                height: 44
                                radius: 14
                                color: "#B3090E1A"
                                border.width: 1
                                border.color: passInput.activeFocus ? root.accentHex : "#2BFFFFFF"

                                TextInput {
                                    id: passInput
                                    anchors {
                                        fill: parent
                                        leftMargin: 14
                                        rightMargin: 14
                                    }
                                    verticalAlignment: TextInput.AlignVCenter
                                    color: "#F8FAFC"
                                    font.pixelSize: 14
                                    echoMode: TextInput.Password
                                    focus: true
                                    enabled: !root.authInProgress
                                    text: root.passwordBuffer
                                    onTextEdited: {
                                        root.passwordBuffer = text;
                                        if (root.isErrorState) {
                                            root.isErrorState = false;
                                            root.statusMessage = "";
                                        }
                                    }
                                    Keys.onReturnPressed: root.submitPassword()
                                    Keys.onEnterPressed: root.submitPassword()

                                    Text {
                                        anchors.fill: parent
                                        verticalAlignment: Text.AlignVCenter
                                        text: "Parola..."
                                        color: "#64748B"
                                        font.pixelSize: 14
                                        visible: passInput.text.length === 0
                                    }
                                }
                            }

                            Rectangle {
                                width: 44
                                height: 44
                                radius: 14
                                color: unlockMouse.pressed ? "#0284C7" : root.accentHex
                                opacity: root.authInProgress ? 0.55 : 1.0

                                Text {
                                    anchors.centerIn: parent
                                    text: "→"
                                    color: "#081018"
                                    font.pixelSize: 18
                                    font.weight: Font.Bold
                                }

                                MouseArea {
                                    id: unlockMouse
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    enabled: !root.authInProgress
                                    onClicked: root.submitPassword()
                                }
                            }
                        }

                        Text {
                            Layout.fillWidth: true
                            visible: root.statusMessage.length > 0
                            text: root.statusMessage
                            color: root.isErrorState ? "#FCA5A5" : "#7DD3FC"
                            font.pixelSize: 12
                            wrapMode: Text.Wrap
                            horizontalAlignment: Text.AlignHCenter
                        }
                    }
                }

                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: "BlazeOS · SolarUI Güvenli Kilit"
                    color: "#64748B"
                    font.pixelSize: 11
                    font.letterSpacing: 0.6
                }
            }

            Component.onCompleted: passInput.forceActiveFocus()
        }
    }

    IpcHandler {
        target: "lock"

        function lock(): void {
            sessionLock.locked = true;
        }

        function isLocked(): bool {
            return sessionLock.locked || sessionLock.secure;
        }
    }
}

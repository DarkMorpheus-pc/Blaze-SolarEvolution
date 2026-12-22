/**
 * Pixie SDDM
 * A minimal SDDM theme inspired by Pixel UI and Material Design 3.
 * Author: xCaptaiN09
 * GitHub: https://github.com/xCaptaiN09/pixie-sddm
 */
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Effects
import "components"

Rectangle {
    id: container
    width: 1920
    height: 1080
    color: config.backgroundColor
    focus: !loginState.visible

    // Force Qt6 Wayland greeter to advertise a visible cursor surface immediately on Weston kiosk-shell
    HoverHandler {
        cursorShape: Qt.ArrowCursor
    }

    // System locale detection (TR / EN)
    readonly property bool isTurkish: Qt.locale().name.toLowerCase().indexOf("tr") === 0

    function trEn(trText, enText) {
        return isTurkish ? trText : enText;
    }

    // User & Session Logic (Root Level)
    property int userIndex: 0
    property int sessionIndex: 0
    property bool isLoggingIn: false

    Component.onCompleted: {
        if (typeof userModel !== "undefined" && userModel.lastIndex >= 0) userIndex = userModel.lastIndex;
        if (typeof sessionModel !== "undefined" && sessionModel.lastIndex >= 0) sessionIndex = sessionModel.lastIndex;
    }

    function cleanName(name) {
        if (!name) return "";
        var s = name.toString();
        if (s.endsWith("/")) s = s.substring(0, s.length - 1);
        if (s.indexOf("/") !== -1) s = s.substring(s.lastIndexOf("/") + 1);
        if (s.indexOf(".desktop") !== -1) s = s.substring(0, s.indexOf(".desktop"));
        s = s.replace(/[-_]/g, ' ');
        return s.charAt(0).toUpperCase() + s.slice(1);
    }

    function doLogin() {
        if (!loginState.visible || isLoggingIn) return;

        var user = "";
        if (typeof userModel !== "undefined" && userModel.count > 0) {
            var idx = container.userIndex;
            if (idx < 0 || idx >= userModel.count) idx = 0;

            var edit = userModel.data(userModel.index(idx, 0), Qt.EditRole);
            var nameRole = userModel.data(userModel.index(idx, 0), Qt.UserRole + 1);
            var display = userModel.data(userModel.index(idx, 0), Qt.DisplayRole);

            user = edit ? edit.toString() : (nameRole ? nameRole.toString() : (display ? display.toString() : ""));
        }

        if (!user || user === "" || user === "User") {
            user = sddm.lastUser;
        }

        if (!user && typeof userModel !== "undefined" && userModel.count > 0) {
            var firstEdit = userModel.data(userModel.index(0, 0), Qt.EditRole);
            user = firstEdit ? firstEdit.toString() : "";
        }

        if (!user) return;

        container.isLoggingIn = true;
        loginState.errorMessage = "";
        var pass = passwordField.text;
        var sess = container.sessionIndex;

        if (typeof sessionModel !== "undefined") {
            if (sess < 0 || sess >= sessionModel.count) sess = 0;
        } else {
            sess = 0;
        }

        console.log("Pixie SDDM: Attempting login for user [" + user + "] session index [" + sess + "]");
        sddm.login(user.trim(), pass, sess);
        loginTimeout.start();
    }

    Timer {
        id: loginTimeout
        interval: 5000
        onTriggered: container.isLoggingIn = false
    }

    Connections {
        target: sddm
        function onLoginFailed() {
            container.isLoggingIn = false
            loginTimeout.stop()
            loginState.isError = true
            loginState.errorMessage = container.trEn("Parola hatalı", "Incorrect password")
            shakeAnimation.start()
            passwordField.text = ""
            passwordField.forceActiveFocus()
        }
        function onLoginSucceeded() {
            loginTimeout.stop()
            loginState.errorMessage = ""
        }
    }

    // Dynamic Color Configuration
    property color extractedAccent: config.accentColor
    property color baseColor: config.backgroundColor
    property color surfaceColor: Qt.lighter(baseColor, 1.3)
    property color surfaceVariantColor: Qt.lighter(baseColor, 1.6)
    property bool uiReady: config.autoColor !== "true" || colorExtractor.processed

    Timer {
        id: colorDelay
        interval: 1000 // Give it a full second
        repeat: true   // Keep trying until we succeed
        running: backgroundImage.status === Image.Ready && !colorExtractor.processed && config.autoColor === "true"
        onTriggered: colorExtractor.requestPaint()
    }

    Canvas {
        id: colorExtractor
        width: 60; height: 60
        x: -100; y: -100 // Off-screen but "visible" for reliable rendering
        z: -1
        renderTarget: Canvas.Image
        property bool processed: false
        property int retries: 0 // Add this to track GPU sync delays

        onPaint: {
            var ctx = getContext("2d");
            var res = 60;
            ctx.clearRect(0, 0, res, res);
            ctx.drawImage(backgroundImage, 0, 0, res, res);
            var imgData = ctx.getImageData(0, 0, res, res).data;

            if (!imgData || imgData.length === 0) return;

            // 36 Buckets (10 degrees each) for high resolution hue detection
            var histogram = new Array(36).fill(0);
            var sampleColors = new Array(36).fill(null);
            var vibrantFound = false;

            // FIX: Check if canvas read pure black (GPU sync delay bug)
            var pixelSum = 0;
            for (var p = 0; p < imgData.length; p++) pixelSum += imgData[p];

            if (pixelSum === 0) {
                retries++;
                if (retries > 3) {
                    // If it's still pure black after 3 tries, it's a true black wallpaper
                    container.extractedAccent = "#D0D0D0";
                    console.log("Pixie SDDM: Pure black wallpaper detected. Using neutral contrast.");
                    processed = true;
                }
                return; // Keep trying if it's just a GPU delay
            }

            // Reset retries if we got pixels
            retries = 0;

            for (var i = 0; i < imgData.length; i += 4) {
                var r = imgData[i] / 255;
                var g = imgData[i+1] / 255;
                var b = imgData[i+2] / 255;
                var pCol = Qt.rgba(r, g, b, 1.0);

                // Filter: Must be colorful and not too dark
                if (pCol.hsvSaturation > 0.3 && pCol.hsvValue > 0.15) {
                    var h = pCol.hsvHue * 360;
                    if (h < 0) continue;

                    var bIdx = Math.floor(h / 10) % 36;
                    var weight = pCol.hsvSaturation * pCol.hsvValue;
                    histogram[bIdx] += weight;

                    if (!sampleColors[bIdx] || weight > (sampleColors[bIdx].hsvSaturation * sampleColors[bIdx].hsvValue)) {
                        sampleColors[bIdx] = pCol;
                    }
                    vibrantFound = true;
                }
            }

            if (!vibrantFound) {
                // Calculate average brightness for monochrome wallpapers (greys/whites)
                var totalBrightness = 0;
                var pixelCount = imgData.length / 4;
                for (var k = 0; k < imgData.length; k += 4) {
                    var r_l = imgData[k] / 255;
                    var g_l = imgData[k+1] / 255;
                    var b_l = imgData[k+2] / 255;
                    totalBrightness += (0.299 * r_l + 0.587 * g_l + 0.114 * b_l);
                }
                var avgBrightness = totalBrightness / pixelCount;

                container.extractedAccent = avgBrightness < 0.5 ? "#D0D0D0" : "#404040";
                console.log("Pixie SDDM: No vibrant colors. Avg brightness: " + avgBrightness.toFixed(2) + ". Using neutral contrast.");
                processed = true;
                return;
            }

            // Merge Red wrap (350-360 and 0-10)
            histogram[0] += histogram[35];

            // Find the most frequent vibrant hue (The Mode)
            var maxCount = -1;
            var winnerIdx = -1;
            for (var j = 0; j < 35; j++) {
                if (histogram[j] > maxCount) {
                    maxCount = histogram[j];
                    winnerIdx = j;
                }
            }

            if (winnerIdx !== -1 && sampleColors[winnerIdx]) {
                var finalColor = sampleColors[winnerIdx];
                var h = finalColor.hsvHue;
                var s = Math.max(0.35, Math.min(0.55, finalColor.hsvSaturation * 0.9));
                container.extractedAccent = Qt.hsva(h, s, 0.95, 1.0);
                console.log("Pixie SDDM: SUCCESS! Extracted Hue: " + (h * 360).toFixed(0) + "°");
                processed = true;
            }
        }
    }

    Connections {
        target: backgroundImage
        function onStatusChanged() {
            if (backgroundImage.status === Image.Ready) {
                colorExtractor.processed = false;
                colorDelay.start();
            }
        }
    }

    FontLoader { id: fontRegular; source: "assets/fonts/FlexRounded-R.ttf" }
    FontLoader { id: fontMedium; source: "assets/fonts/FlexRounded-M.ttf" }
    FontLoader { id: fontBold; source: "assets/fonts/FlexRounded-B.ttf" }
    FontLoader { id: iconFont; source: "assets/fonts/MaterialDesignIcons.ttf" }

    property var availableFonts: Qt.fontFamilies()
    property string activeFontRegular: (config.fontFamily && config.fontFamily.length > 0 && availableFonts.indexOf(config.fontFamily) >= 0) ? config.fontFamily : fontRegular.name
    property string activeFontBold:    (config.fontFamily && config.fontFamily.length > 0 && availableFonts.indexOf(config.fontFamily) >= 0) ? config.fontFamily : fontBold.name

    Image {
        id: backgroundImage
        source: config.background
        anchors.fill: parent
        fillMode: Image.PreserveAspectCrop
        scale: container.isLoggingIn ? 1.025 : 1.0
        Behavior on scale {
            NumberAnimation {
                duration: 380
                easing.type: Easing.InOutCubic
            }
        }
        onStatusChanged: {
            if (status === Image.Error && source !== Qt.resolvedUrl("assets/background.jpg")) {
                source = Qt.resolvedUrl("assets/background.jpg");
            }
        }
    }

    // High-Quality Standalone Blur (Qt6 Native)
    MultiEffect {
        id: backgroundBlur
        anchors.fill: parent
        source: backgroundImage
        blurEnabled: true
        blur: (loginState.visible && !container.isLoggingIn) ? 1.0 : 0.0
        opacity: (loginState.visible && !container.isLoggingIn) ? 1.0 : 0.0
        autoPaddingEnabled: false

        Behavior on opacity { NumberAnimation { duration: 400; easing.type: Easing.InOutQuad } }
        Behavior on blur { NumberAnimation { duration: 400; easing.type: Easing.InOutQuad } }
    }

    Rectangle {
        anchors.fill: parent
        color: "black"
        opacity: loginState.visible ? 0.6 : 0.4
        Behavior on opacity { NumberAnimation { duration: 400 } }
    }

    PowerBar {
        anchors {
            top: parent.top
            right: parent.right
            topMargin: 30
            rightMargin: 40
        }
        textColor: container.extractedAccent
        fontFamily: container.activeFontRegular
        z: 100
        opacity: container.uiReady ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 300 } }
    }

    Shortcut {
        sequence: "Escape"
        enabled: loginState.visible
        onActivated: {
            loginState.visible = false;
            loginState.isError = false;
            loginState.errorMessage = "";
            passwordField.text = "";
            container.focus = true;
        }
    }

    Shortcut {
        sequences: ["Return", "Enter"]
        enabled: loginState.visible
        onActivated: container.doLogin()
    }

    // Active Pixel clock style & optional custom font path
    readonly property string activeClockStyle: {
        var raw = (config.clockStyle !== undefined && config.clockStyle !== null)
            ? config.clockStyle.toString().trim().toLowerCase()
            : "classic";
        if (raw === "dynamic" || raw === "small" || raw === "overlap" || raw === "inflate" || raw === "puff" || raw === "liquid" || raw === "frosted")
            return raw;
        return "classic";
    }
    readonly property string activeCustomClockFont: (config.customClockFont !== undefined && config.customClockFont !== null)
        ? config.customClockFont.toString().trim()
        : ""
    readonly property bool isSmallPixelClock: activeClockStyle === "small" && pixelClockLoader.status === Loader.Ready

    property string clockHoursText: "00"
    property string clockMinutesText: "00"
    property string clockAmPmText: ""

    function refreshPixelClockTime() {
        var now = new Date();
        var h = now.getHours();
        var m = now.getMinutes();
        var ampm = "";
        if (config.use24HourClock !== "true") {
            ampm = h >= 12 ? (container.isTurkish ? "ÖS" : "PM") : (container.isTurkish ? "ÖÖ" : "AM");
            h = h % 12;
            if (h === 0) h = 12;
        }
        container.clockHoursText = h < 10 ? ("0" + h) : ("" + h);
        container.clockMinutesText = m < 10 ? ("0" + m) : ("" + m);
        container.clockAmPmText = ampm;
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: container.refreshPixelClockTime()
    }

    Text {
        id: dateText
        text: mainClock.dateStr
        color: container.extractedAccent
        font.pixelSize: 22
        font.family: activeFontRegular
        visible: !(container.isSmallPixelClock && !loginState.visible)
        anchors {
            top: parent.top
            left: parent.left
            topMargin: 50
            leftMargin: 60
        }
        opacity: container.uiReady ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 300 } }
    }

    Item {
        id: lockState
        anchors.fill: parent
        visible: !loginState.visible
        opacity: visible ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 400 } }

        Clock {
            id: mainClock
            anchors.centerIn: parent
            backgroundSource: config.background
            baseAccent: container.extractedAccent
            fontFamily: container.activeFontRegular
            visible: container.activeClockStyle === "classic" || pixelClockLoader.status !== Loader.Ready
            opacity: container.uiReady ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: 300 } }
        }

        Loader {
            id: pixelClockLoader
            active: container.activeClockStyle !== "classic"
            source: "file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml"
            anchors.centerIn: container.activeClockStyle === "small" ? undefined : parent
            anchors.top: container.activeClockStyle === "small" ? parent.top : undefined
            anchors.left: container.activeClockStyle === "small" ? parent.left : undefined
            anchors.topMargin: container.activeClockStyle === "small" ? 48 : 0
            anchors.leftMargin: container.activeClockStyle === "small" ? 56 : 0
            opacity: container.uiReady ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: 300 } }
            onLoaded: {
                if (!item) return;
                item.clockStyle = Qt.binding(function() { return container.activeClockStyle; });
                item.hoursText = Qt.binding(function() { return container.clockHoursText; });
                item.minutesText = Qt.binding(function() { return container.clockMinutesText; });
                item.amPmText = Qt.binding(function() { return container.clockAmPmText; });
                item.accentColor = Qt.binding(function() { return container.extractedAccent; });
                item.customFontPath = Qt.binding(function() { return container.activeCustomClockFont; });
                item.fallbackFontFamily = Qt.binding(function() { return container.activeFontBold; });
                item.backdropSourceItem = backgroundImage;
                item.pixelScale = Qt.binding(function() {
                    var base = Math.max(0.75, Math.min(1.25, container.height / 1080.0));
                    return container.activeClockStyle === "small" ? base : base * 1.05;
                });
            }
        }

        // Date tucked directly under compact Small clock (matches Pixel Small layout)
        Text {
            id: smallModeDateText
            visible: container.isSmallPixelClock
            text: mainClock.dateStr
            color: container.extractedAccent
            font.pixelSize: 22
            font.family: activeFontRegular
            anchors {
                top: pixelClockLoader.bottom
                left: pixelClockLoader.left
                topMargin: 8
                leftMargin: 6
            }
            opacity: container.uiReady ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: 300 } }
        }

        Text {
            text: container.trEn("Kilidi açmak için bir tuşa basın veya tıklayın", "Press any key or click to unlock")
            color: config.textColor
            font.pixelSize: 16
            font.family: activeFontRegular
            anchors {
                bottom: parent.bottom
                horizontalCenter: parent.horizontalCenter
                bottomMargin: 100
            }
            opacity: 0.6
        }

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.ArrowCursor
            onClicked: {
                loginState.visible = true;
                passwordField.forceActiveFocus();
            }
        }
    }

    Item {
        id: loginState
        anchors.fill: parent
        visible: false
        opacity: visible ? 1 : 0
        z: 10
        Behavior on opacity { NumberAnimation { duration: 400 } }

        onVisibleChanged: {
            if (visible) passwordField.forceActiveFocus();
        }

        property bool isError: false
        property string errorMessage: ""
        SequentialAnimation {
            id: shakeAnimation
            loops: 2
            PropertyAnimation { target: loginCard; property: "x"; from: (container.width - loginCard.width)/2; to: (container.width - loginCard.width)/2 - 10; duration: 50; easing.type: Easing.InOutQuad }
            PropertyAnimation { target: loginCard; property: "x"; from: (container.width - loginCard.width)/2 - 10; to: (container.width - loginCard.width)/2 + 10; duration: 50; easing.type: Easing.InOutQuad }
            PropertyAnimation { target: loginCard; property: "x"; from: (container.width - loginCard.width)/2 + 10; to: (container.width - loginCard.width)/2; duration: 50; easing.type: Easing.InOutQuad }
            onStopped: isError = false
        }

        Rectangle {
            id: loginCard
            width: 380
            // Dynamic height: Expands smoothly when error or NumLock text appears
            height: 480 + (numLockIndicator.visible ? 40 : 0) + (loginErrorText.visible ? 28 : 0)
            x: (parent.width - width) / 2
            y: (parent.height - 480) / 2
            color: loginState.isError ? "#442222" : baseColor
            opacity: 0.7
            radius: 32

            Behavior on color { ColorAnimation { duration: 200 } }
            // Beautiful MD3 bounce/jiggle animation when card resizes
            Behavior on height { NumberAnimation { duration: 300; easing.type: Easing.InOutQuad } }
            // Also animate Y position so it stays perfectly centered when height changes
            Behavior on y { NumberAnimation { duration: 300; easing.type: Easing.OutBack } }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 40
                spacing: 15

                Item {
                    Layout.preferredWidth: 120
                    Layout.preferredHeight: 120
                    Layout.alignment: Qt.AlignHCenter

                    Rectangle {
                        id: avatarFallback
                        anchors.fill: parent
                        color: surfaceColor
                        radius: width / 2
                        visible: avatar.status !== Image.Ready

                        Text {
                            anchors.centerIn: parent
                            text: {
                                var n = "";
                                if (typeof userModel !== "undefined" && userModel.count > 0) {
                                    var d = userModel.data(userModel.index(container.userIndex, 0), Qt.DisplayRole);
                                    var nr = userModel.data(userModel.index(container.userIndex, 0), Qt.UserRole + 1);
                                    n = d ? d.toString() : (nr ? nr.toString() : "U");
                                } else {
                                    n = sddm.lastUser ? sddm.lastUser : "U";
                                }
                                return n.charAt(0).toUpperCase();
                            }
                            color: container.extractedAccent
                            font.pixelSize: 48
                            font.family: activeFontBold
                            font.weight: Font.Bold
                        }
                    }

                    // Bulletproof Circular Avatar (Canvas method with aspect-ratio center-crop)
                    Canvas {
                        id: avatarCanvas
                        anchors.fill: parent
                        visible: avatar.status === Image.Ready

                        onPaint: {
                            var ctx = getContext("2d");
                            ctx.reset();
                            ctx.clearRect(0, 0, width, height);
                            if (avatar.status !== Image.Ready || avatar.implicitWidth <= 0 || avatar.implicitHeight <= 0) {
                                return;
                            }
                            ctx.save();
                            ctx.beginPath();
                            ctx.arc(width / 2, height / 2, width / 2, 0, 2 * Math.PI);
                            ctx.closePath();
                            ctx.clip();
                            // Center-crop non-square profile pictures so portraits never stretch
                            var iw = avatar.implicitWidth;
                            var ih = avatar.implicitHeight;
                            var side = Math.min(iw, ih);
                            var sx = (iw - side) / 2;
                            var sy = (ih - side) / 2;
                            ctx.drawImage(avatar, sx, sy, side, side, 0, 0, width, height);
                            ctx.restore();
                        }

                        Timer {
                            id: repaintTimer
                            interval: 120
                            onTriggered: avatarCanvas.requestPaint()
                        }

                        Image {
                            id: avatar
                            anchors.fill: parent
                            fillMode: Image.PreserveAspectCrop
                            smooth: true
                            cache: false
                            visible: false

                            function resolveAvatarSource() {
                                if (typeof userModel !== "undefined" && userModel.count > 0) {
                                    var idx = container.userIndex;
                                    if (idx < 0 || idx >= userModel.count) idx = 0;
                                    var icon = userModel.data(userModel.index(idx, 0), Qt.UserRole + 3);
                                    if (icon) {
                                        var s = icon.toString().trim();
                                        // Accept standard image files and SDDM <user>.face.icon portraits,
                                        // while skipping the stock generic /.face.icon fallback stub.
                                        if (s.length > 0 && !s.endsWith("/.face.icon")) {
                                            if (s.match(/\.(jpg|jpeg|png|bmp|webp|svg|icon)$/i) || s.indexOf("AccountsService/icons/") !== -1) {
                                                if (s.indexOf("://") === -1 && s.charAt(0) === "/") {
                                                    return "file://" + s;
                                                }
                                                return s;
                                            }
                                        }
                                    }
                                }
                                return "";
                            }

                            source: resolveAvatarSource()

                            Connections {
                                target: container
                                function onUserIndexChanged() {
                                    avatar.source = avatar.resolveAvatarSource();
                                    avatarCanvas.requestPaint();
                                }
                            }

                            onStatusChanged: {
                                if (status === Image.Ready) {
                                    avatarCanvas.requestPaint();
                                    repaintTimer.restart();
                                } else {
                                    avatarCanvas.requestPaint();
                                }
                            }
                        }
                    }
                }

                Item {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: userNameLabel.width + 40
                    Layout.preferredHeight: userNameLabel.height + 20
                    Layout.topMargin: 10

                    Rectangle {
                        anchors.fill: parent
                        color: "white"
                        opacity: userClickArea.pressed ? 0.2 : 0
                        radius: 12
                        Behavior on opacity { NumberAnimation { duration: 100 } }
                    }

                    Text {
                        id: userNameLabel
                        anchors.centerIn: parent
                        text: {
                            if (typeof userModel !== "undefined" && userModel.count > 0) {
                                var idx = container.userIndex;
                                var modelIdx = userModel.index(idx, 0);
                                var display = userModel.data(modelIdx, Qt.DisplayRole);
                                var edit = userModel.data(modelIdx, Qt.EditRole);
                                var nr = userModel.data(modelIdx, Qt.UserRole + 1);
                                var realName = userModel.data(modelIdx, Qt.UserRole + 2);
                                var finalName = display ? display.toString() : (realName ? realName.toString() : (nr ? nr.toString() : (edit ? edit.toString() : container.trEn("Kullanıcı", "User"))));
                                return cleanName(finalName) + (userModel.count > 1 ? " ▾" : "");
                            }
                            return cleanName(sddm.lastUser ? sddm.lastUser : container.trEn("Kullanıcı", "User"));
                        }
                        color: "white"
                        font.pixelSize: 24
                        font.weight: Font.Bold
                        font.family: activeFontRegular
                    }

                    MouseArea {
                        id: userClickArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: userPopup.open()
                    }
                    ToolTip.visible: userClickArea.containsMouse && typeof userModel !== "undefined" && userModel.count > 1
                    ToolTip.delay: 250
                    ToolTip.text: container.trEn("Kullanıcı değiştir", "Switch user")

                    scale: userClickArea.pressed ? 0.95 : 1.0
                    Behavior on scale { NumberAnimation { duration: 100 } }
                }

                Rectangle {
                    id: sessionPill
                    visible: typeof sessionModel !== "undefined" && sessionModel.count > 1
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: 180
                    Layout.preferredHeight: 36
                    color: (sessionClickArea.pressed || sessionPopup.opened) ? surfaceVariantColor : surfaceColor
                    radius: 18
                    border.width: 1
                    border.color: (sessionClickArea.pressed || sessionPopup.opened) ? container.extractedAccent : surfaceVariantColor

                    scale: sessionClickArea.pressed ? 0.95 : 1.0
                    Behavior on scale { NumberAnimation { duration: 100 } }

                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Text {
                            text: "󰟀"
                            color: container.extractedAccent
                            font.pixelSize: 16
                            font.family: iconFont.name
                        }
                        Text {
                            text: {
                                if (typeof sessionModel !== "undefined" && sessionModel.count > 0) {
                                    var idx = container.sessionIndex;
                                    var modelIdx = sessionModel.index(idx, 0);
                                    var n = sessionModel.data(modelIdx, Qt.UserRole + 4);
                                    var f = sessionModel.data(modelIdx, Qt.UserRole + 2);
                                    var d = sessionModel.data(modelIdx, Qt.DisplayRole);
                                    var finalName = n ? n.toString() : (f ? f.toString() : (d ? d.toString() : container.trEn("Oturum ", "Session ") + (idx + 1)));
                                    return cleanName(finalName) + (sessionModel.count > 1 ? " ▾" : "");
                                }
                                return "SolarUI";
                            }
                            color: "white"
                            font.pixelSize: 13
                            font.family: activeFontRegular
                            font.weight: Font.Medium
                        }
                    }

                    MouseArea {
                        id: sessionClickArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: sessionPopup.open()
                    }
                    ToolTip.visible: sessionClickArea.containsMouse
                    ToolTip.delay: 250
                    ToolTip.text: container.trEn("Oturum seç", "Select session")
                }

                TextField {
                    id: passwordField
                    Layout.topMargin: 30 // Keeps space above it static
                    echoMode: TextInput.Password
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    font.pixelSize: 18
                    color: "white"
                    focus: loginState.visible
                    enabled: !container.isLoggingIn

                    background: Rectangle {
                        color: surfaceColor
                        radius: 16
                        border.width: parent.activeFocus ? 2 : 0
                        border.color: container.extractedAccent
                        opacity: parent.enabled ? 1.0 : 0.5
                    }

                    Text {
                        text: container.trEn("Parolanızı girin", "Enter password")
                        color: "gray"
                        font.pixelSize: 16
                        font.family: activeFontRegular
                        visible: !parent.text
                        anchors.centerIn: parent
                        opacity: 0.6
                    }

                    onTextChanged: {
                        if (text.length > 0 && loginState.errorMessage.length > 0) {
                            loginState.errorMessage = "";
                        }
                    }

                    onAccepted: container.doLogin()
                }

                Text {
                    id: loginErrorText
                    text: loginState.errorMessage
                    color: "#F87171"
                    font.pixelSize: 13
                    font.family: activeFontRegular
                    font.weight: Font.Medium
                    Layout.alignment: Qt.AlignHCenter
                    visible: loginState.errorMessage.length > 0
                    opacity: visible ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: 200 } }
                }

                Text {
                    id: numLockIndicator
                    text: container.trEn("Num Lock açık", "Num Lock on")
                    color: container.extractedAccent
                    font.pixelSize: 14
                    font.family: activeFontRegular
                    font.weight: Font.Medium
                    Layout.alignment: Qt.AlignHCenter
                    visible: {
                        if (typeof keyboard !== "undefined" && typeof keyboard.numLock !== "undefined") return keyboard.numLock;
                        return false;
                    }
                    opacity: visible ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: 200 } }
                }

                RoundButton {
                    id: loginButton
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: 64
                    Layout.preferredHeight: 64
                    focusPolicy: Qt.NoFocus
                    enabled: !container.isLoggingIn
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    ToolTip.visible: loginButton.hovered
                    ToolTip.delay: 250
                    ToolTip.text: container.trEn("Giriş yap", "Sign in")

                    contentItem: Text {
                        text: container.isLoggingIn ? "⋯" : "→"
                        color: "white"
                        font.pixelSize: 32
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }

                    background: Rectangle {
                        color: container.isLoggingIn ? surfaceVariantColor : (loginButton.pressed ? Qt.darker(container.extractedAccent, 1.1) : container.extractedAccent)
                        radius: 32
                        opacity: container.isLoggingIn ? 0.5 : 1.0
                    }

                    onClicked: {
                        container.doLogin();
                    }
                }

                Item { Layout.fillHeight: true } // ADD THIS LINE HERE AT THE BOTTOM
            }
        }
    }

    Keys.onPressed: function(event) {
        if (!loginState.visible) {
            loginState.visible = true;
            passwordField.forceActiveFocus();
            event.accepted = true;
        }
    }

    Popup {
        id: userPopup
        width: 260
        height: (typeof userModel !== "undefined") ? Math.min(300, userModel.count * 50 + 20) : 100
        x: (parent.width - width) / 2
        y: (parent.height - height) / 2 - 50
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        onOpened: userList.forceActiveFocus()
        background: Rectangle {
            color: baseColor
            radius: 24
            opacity: 0.95
            border.color: surfaceVariantColor
            border.width: 1
        }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 200 } }
        ListView {
            id: userList
            anchors.fill: parent
            anchors.margins: 10
            model: (typeof userModel !== "undefined") ? userModel : null
            spacing: 5
            clip: true
            focus: true
            currentIndex: container.userIndex
            highlightFollowsCurrentItem: true
            delegate: ItemDelegate {
                width: parent.width
                height: 40
                property bool isCurrent: index === userList.currentIndex
                background: Rectangle {
                    color: isCurrent ? surfaceVariantColor : (hovered ? surfaceColor : "transparent")
                    radius: 12
                    Rectangle {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: 8
                        width: 4
                        height: isCurrent ? 16 : 0
                        color: container.extractedAccent
                        radius: 2
                        Behavior on height { NumberAnimation { duration: 150 } }
                    }
                }
                contentItem: RowLayout {
                    anchors.fill: parent
                    spacing: 0
                    Item { Layout.preferredWidth: 20 }
                    Rectangle {
                        Layout.preferredWidth: 28
                        Layout.preferredHeight: 28
                        Layout.alignment: Qt.AlignVCenter
                        color: isCurrent ? container.extractedAccent : surfaceVariantColor
                        radius: 14
                        Text {
                            anchors.centerIn: parent
                            text: {
                                var mIdx = userModel.index(index, 0);
                                var d = userModel.data(mIdx, Qt.DisplayRole);
                                var n_r = userModel.data(mIdx, Qt.UserRole + 1);
                                var finalVal = d ? d.toString() : (n_r ? n_r.toString() : "U");
                                return finalVal.charAt(0).toUpperCase();
                            }
                            color: isCurrent ? baseColor : "white"
                            font.pixelSize: 12
                            font.family: activeFontBold
                            font.weight: Font.Bold
                        }
                    }
                    Item { Layout.preferredWidth: 12 }
                    Text {
                        Layout.fillWidth: true
                        text: {
                            var mIdx = userModel.index(index, 0);
                            var d = userModel.data(mIdx, Qt.DisplayRole);
                            var n_r = userModel.data(mIdx, Qt.UserRole + 1);
                            var r = userModel.data(mIdx, Qt.UserRole + 2);
                            var e = userModel.data(mIdx, Qt.EditRole);
                            return cleanName(d ? d : (r ? r : (n_r ? n_r : e)));
                        }
                        color: isCurrent ? "white" : (hovered ? "#DDDDDD" : "#AAAAAA")
                        font.pixelSize: 15
                        font.family: activeFontRegular
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        rightPadding: 60
                        elide: Text.ElideRight
                    }
                }
                onClicked: {
                    container.userIndex = index;
                    userPopup.close();
                }
            }
            Keys.onDownPressed: incrementCurrentIndex()
            Keys.onUpPressed: decrementCurrentIndex()
            Keys.onReturnPressed: { container.userIndex = currentIndex; userPopup.close(); }
            Keys.onEnterPressed: { container.userIndex = currentIndex; userPopup.close(); }
        }
    }

    Popup {
        id: sessionPopup
        width: 260
        height: (typeof sessionModel !== "undefined") ? Math.min(250, sessionModel.count * 50 + 20) : 100
        x: (parent.width - width) / 2
        y: (parent.height - height) / 2 + 80
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        onOpened: sessionList.forceActiveFocus()
        background: Rectangle {
            color: baseColor
            radius: 24
            opacity: 0.95
            border.color: surfaceVariantColor
            border.width: 1
        }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 200 } }
        ListView {
            id: sessionList
            anchors.fill: parent
            anchors.margins: 10
            model: (typeof sessionModel !== "undefined") ? sessionModel : null
            spacing: 5
            clip: true
            focus: true
            currentIndex: container.sessionIndex
            highlightFollowsCurrentItem: true
            delegate: ItemDelegate {
                width: parent.width
                height: 40
                property bool isCurrent: index === sessionList.currentIndex
                background: Rectangle {
                    color: isCurrent ? surfaceVariantColor : (hovered ? surfaceColor : "transparent")
                    radius: 12
                    Rectangle {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: 8
                        width: 4
                        height: isCurrent ? 16 : 0
                        color: container.extractedAccent
                        radius: 2
                        Behavior on height { NumberAnimation { duration: 150 } }
                    }
                }
                contentItem: RowLayout {
                    anchors.fill: parent
                    spacing: 0
                    Item { Layout.preferredWidth: 20 }
                    Text {
                        Layout.preferredWidth: 40
                        text: "󰟀"
                        color: isCurrent ? container.extractedAccent : "gray"
                        font.pixelSize: 16
                        font.family: iconFont.name
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                    Text {
                        Layout.fillWidth: true
                        text: {
                            var n_val = sessionModel.data(sessionModel.index(index, 0), Qt.UserRole + 4);
                            var f_val = sessionModel.data(sessionModel.index(index, 0), Qt.UserRole + 2);
                            return cleanName(n_val ? n_val : f_val);
                        }
                        color: isCurrent ? "white" : "#AAAAAA"
                        font.pixelSize: 14
                        font.family: activeFontRegular
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        rightPadding: 60
                        elide: Text.ElideRight
                    }
                }
                onClicked: {
                    container.sessionIndex = index;
                    sessionPopup.close();
                }
            }
            Keys.onDownPressed: incrementCurrentIndex()
            Keys.onUpPressed: decrementCurrentIndex()
            Keys.onReturnPressed: { container.sessionIndex = currentIndex; sessionPopup.close(); }
            Keys.onEnterPressed: { container.sessionIndex = currentIndex; sessionPopup.close(); }
        }
    }
}

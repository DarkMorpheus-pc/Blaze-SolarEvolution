import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// BlazeOS Anti-Cheat-Safe Real-Time Game Subtitle Overlay
// 100% click-through Wayland LayerShell surface (mask: Region {}) — never steals game focus
// or injects into game processes. Reads live atomic state JSON written by solar-shell subtitle daemon.
ShellRoot {
    id: root

    property string stateFilePath: Quickshell.env("BLAZE_SUBTITLE_STATE_FILE")
    property bool subtitleVisible: false
    property string translatedText: ""
    property string sourceText: ""
    property string engineBadge: ""
    property string overlayMode: "above"
    property real regionX: 0.12
    property real regionY: 0.78
    property real regionW: 0.76
    property real regionH: 0.18
    property int fontSizePx: 24
    property real bgOpacity: 0.82
    property bool showBadge: true
    property bool instantHide: false
    property double expiresAtMs: 0
    property string lastRawJson: ""

    function applyStateJson(rawText) {
        if (!rawText || rawText.trim().length === 0) return;
        if (rawText === root.lastRawJson) return;
        try {
            var d = JSON.parse(rawText);
            root.lastRawJson = rawText;
            if (d.shutdown === true) {
                Qt.quit();
                return;
            }
            root.translatedText = d.translated ? String(d.translated) : "";
            root.sourceText = d.source_text ? String(d.source_text) : "";
            root.engineBadge = d.badge ? String(d.badge) : "";
            root.overlayMode = d.overlay_mode === "cover" ? "cover" : "above";
            if (typeof d.region_x === "number") root.regionX = Math.max(0.0, Math.min(0.85, d.region_x));
            if (typeof d.region_y === "number") root.regionY = Math.max(0.0, Math.min(0.90, d.region_y));
            if (typeof d.region_w === "number") root.regionW = Math.max(0.15, Math.min(1.0 - root.regionX, d.region_w));
            if (typeof d.region_h === "number") root.regionH = Math.max(0.08, Math.min(1.0 - root.regionY, d.region_h));
            if (typeof d.font_size_px === "number") root.fontSizePx = Math.max(14, Math.min(48, Math.round(d.font_size_px)));
            if (typeof d.bg_opacity === "number") root.bgOpacity = Math.max(0.25, Math.min(0.98, d.bg_opacity));
            if (typeof d.show_badge === "boolean") root.showBadge = d.show_badge;
            var ttlMs = (typeof d.ttl_ms === "number" && d.ttl_ms > 0) ? d.ttl_ms : 6000;
            var nextVisible = d.visible === true && root.translatedText.length > 0;
            root.instantHide = !nextVisible && d.instant_hide === true;
            if (nextVisible) {
                root.subtitleVisible = true;
                root.expiresAtMs = Date.now() + ttlMs;
            } else {
                root.subtitleVisible = false;
            }
        } catch (e) {
            // Ignore partial/transient reads during atomic replace
        }
    }

    FileView {
        id: stateReader
        path: root.stateFilePath
        watchChanges: true
        onLoaded: root.applyStateJson(text())
        onFileChanged: reload()
    }

    Timer {
        interval: 250
        running: true
        repeat: true
        onTriggered: {
            if (root.stateFilePath && root.stateFilePath.length > 0) {
                stateReader.reload();
            }
            if (root.subtitleVisible && root.expiresAtMs > 0 && Date.now() > root.expiresAtMs) {
                root.subtitleVisible = false;
            }
        }
    }

    PanelWindow {
        id: overlayWin
        anchors {
            top: true
            bottom: true
            left: true
            right: true
        }
        color: "transparent"
        WlrLayershell.namespace: "blaze-subtitle-overlay"
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.exclusionMode: ExclusionMode.Ignore
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
        // Strictly empty input mask: 100% click-through for fullscreen games & desktop
        mask: Region {}

        TextMetrics {
            id: subtitleMetrics
            font.family: "Inter"
            font.pixelSize: root.fontSizePx
            font.weight: Font.DemiBold
            text: root.translatedText
        }

        Item {
            id: pillAnchor
            width: Math.max(260, overlayWin.width * root.regionW)
            height: subtitlePill.implicitHeight
            x: (overlayWin.width * root.regionX) + ((overlayWin.width * root.regionW) - width) * 0.5
            y: {
                var baseTop = overlayWin.height * root.regionY;
                var bandH = overlayWin.height * root.regionH;
                if (root.overlayMode === "above") {
                    var aboveY = baseTop - height - 10;
                    if (aboveY >= 16) {
                        return aboveY;
                    }
                    // Top-strip preset: flip cleanly below the capture band instead of overlapping it
                    return Math.min(overlayWin.height - height - 12, baseTop + bandH + 10);
                }
                return Math.max(16, Math.min(overlayWin.height - height - 12, baseTop + (bandH - height) * 0.5));
            }
            opacity: root.subtitleVisible ? 1.0 : 0.0
            visible: opacity > 0.01

            Behavior on opacity {
                enabled: !root.instantHide
                NumberAnimation {
                    duration: 130
                    easing.type: Easing.OutCubic
                }
            }

            Rectangle {
                id: subtitlePill
                anchors.horizontalCenter: parent.horizontalCenter
                width: Math.min(
                    pillAnchor.width,
                    Math.max(
                        280,
                        Math.max(subtitleMetrics.advanceWidth, badgeText.visible ? badgeText.implicitWidth : 0) + 48
                    )
                )
                implicitHeight: textCol.implicitHeight + 24
                radius: 12
                color: Qt.rgba(0.05, 0.06, 0.09, root.bgOpacity)
                border.width: 1
                border.color: Qt.rgba(1.0, 0.58, 0.22, 0.38)

                Column {
                    id: textCol
                    anchors.centerIn: parent
                    width: Math.max(120, subtitlePill.width - 44)
                    spacing: 4

                    Text {
                        id: subtitleText
                        width: textCol.width
                        text: root.translatedText
                        color: "#F8FAFC"
                        font.family: "Inter"
                        font.pixelSize: root.fontSizePx
                        font.weight: Font.DemiBold
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        style: Text.Outline
                        styleColor: "#E0000000"
                    }

                    Text {
                        id: badgeText
                        visible: root.showBadge && root.engineBadge.length > 0
                        width: textCol.width
                        horizontalAlignment: Text.AlignHCenter
                        text: root.engineBadge
                        color: "#CBD5E1"
                        font.family: "Inter"
                        font.pixelSize: 11
                        font.weight: Font.Medium
                        opacity: 0.78
                    }
                }
            }
        }
    }
}

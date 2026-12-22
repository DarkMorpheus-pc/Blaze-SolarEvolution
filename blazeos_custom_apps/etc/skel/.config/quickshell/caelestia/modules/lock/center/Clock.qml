pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import Caelestia.Config
import qs.components
import qs.services

Item {
    id: root

    required property real centerScale
    property Item backdropSourceItem: null

    property string pixelStyle: "classic"
    property string pixelCustomFont: ""

    function normalizePixelStyle(raw) {
        const s = (raw || "classic").toString().trim().toLowerCase();
        if (s === "dynamic" || s === "small" || s === "overlap" || s === "inflate" || s === "puff" || s === "liquid" || s === "frosted")
            return s;
        return "classic";
    }

    readonly property string solarStateDir: {
        const xdg = (Quickshell.env("XDG_STATE_HOME") || "").trim();
        if (xdg.length > 0)
            return xdg + "/solar";
        return (Quickshell.env("HOME") || "") + "/.local/state/solar";
    }

    FileView {
        id: lockClockStateView
        path: root.solarStateDir + "/lock_clock.json"
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            try {
                const parsed = JSON.parse(text());
                if (parsed && typeof parsed === "object") {
                    if (typeof parsed.style === "string")
                        root.pixelStyle = root.normalizePixelStyle(parsed.style);
                    if (typeof parsed.customFont === "string")
                        root.pixelCustomFont = parsed.customFont.trim();
                }
            } catch (e) {
                root.pixelStyle = "classic";
            }
        }
    }

    readonly property bool usePixelFace: root.pixelStyle !== "classic" && pixelClockLoader.status === Loader.Ready

    function calcTopOff(metrics: TextMetrics): real {
        return metrics.tightBoundingRect.y - metrics.boundingRect.y;
    }

    implicitWidth: root.usePixelFace
        ? Math.max(1, pixelClockLoader.implicitWidth)
        : (hours.implicitWidth + minutes.implicitWidth + Tokens.spacing.small)
    implicitHeight: root.usePixelFace
        ? Math.max(1, pixelClockLoader.implicitHeight)
        : hourMetrics.tightBoundingRect.height

    Loader {
        id: pixelClockLoader
        anchors.centerIn: parent
        active: root.pixelStyle !== "classic"
        visible: root.usePixelFace
        source: "file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml"
        onLoaded: {
            if (!item) return;
            item.clockStyle = Qt.binding(() => root.pixelStyle);
            item.hoursText = Qt.binding(() => Time.hourStr);
            item.minutesText = Qt.binding(() => Time.minuteStr);
            item.amPmText = Qt.binding(() => GlobalConfig.services.useTwelveHourClock ? Time.amPmStr : "");
            item.accentColor = Qt.binding(() => Colours.palette.m3primary);
            item.customFontPath = Qt.binding(() => root.pixelCustomFont);
            item.backdropSourceItem = Qt.binding(() => root.backdropSourceItem);
            item.pixelScale = Qt.binding(() => (root.pixelStyle === "small" ? 0.72 : ((root.pixelStyle === "liquid" || root.pixelStyle === "frosted") ? 0.62 : 0.48)) * root.centerScale);
        }
    }

    StyledText {
        id: hours

        visible: !root.usePixelFace
        y: -root.calcTopOff(hourMetrics)
        text: Time.hourStr
        color: Colours.palette.m3primary
        font: Tokens.font.headline.builders.large.scale(7 * root.centerScale).width(30).build()
        renderType: Text.CurveRendering

        TextMetrics {
            id: hourMetrics

            text: hours.text
            font: hours.font
        }
    }

    StyledText {
        id: minutes

        visible: !root.usePixelFace
        anchors.right: parent.right
        y: -root.calcTopOff(minuteMetrics)

        text: Time.minuteStr
        color: Colours.palette.m3secondary
        font: Tokens.font.headline.builders.large.scale((GlobalConfig.services.useTwelveHourClock ? 3.8 : 7) * root.centerScale).width(30).build()
        renderType: Text.CurveRendering

        TextMetrics {
            id: minuteMetrics

            text: minutes.text
            font: minutes.font
        }
    }

    Loader {
        visible: !root.usePixelFace
        anchors.left: minutes.left
        anchors.leftMargin: minuteMetrics.tightBoundingRect.x
        y: hourMetrics.tightBoundingRect.height - implicitHeight

        active: GlobalConfig.services.useTwelveHourClock && !root.usePixelFace
        asynchronous: true

        sourceComponent: StyledRect {
            color: Colours.tPalette.m3surfaceContainerHigh
            radius: Tokens.rounding.large

            implicitWidth: minuteMetrics.tightBoundingRect.width
            implicitHeight: amPmMetrics.tightBoundingRect.height + Tokens.padding.large * 2

            StyledText {
                id: amPm

                anchors.centerIn: parent
                width: amPmMetrics.tightBoundingRect.width
                height: amPmMetrics.tightBoundingRect.height
                transform: Translate {
                    x: -amPmMetrics.tightBoundingRect.x
                    y: -root.calcTopOff(amPm)
                }

                text: Time.amPmStr
                color: Colours.palette.m3onSurface
                font: Tokens.font.headline.builders.small.scale(2 * root.centerScale).width(30).build()

                TextMetrics {
                    id: amPmMetrics

                    text: amPm.text
                    font: amPm.font
                }
            }
        }
    }
}

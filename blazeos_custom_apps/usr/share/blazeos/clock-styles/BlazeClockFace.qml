pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Effects

/**
 * BlazeOS Unified Pixel-Inspired Lock Screen & SDDM Clock Component.
 * Pure Qt6 (QtQuick + QtQuick.Effects) — zero legacy compatibility or shell-only imports,
 * shared identically by Pixie SDDM, blaze-lock, ii-p3drovfx, end4-pC, and Caelestia.
 * Bundled typography is 100% SIL OFL 1.1 (Google Sans Flex, Cherry Bomb One, DynaPuff).
 */
Item {
    id: root

    // Public API
    property string clockStyle: "classic" // "classic" | "dynamic" | "small" | "overlap" | "inflate" | "puff" | "liquid" | "frosted"
    property string hoursText: "17"
    property string minutesText: "39"
    property string amPmText: ""
    property color accentColor: "#38BDF8"
    property bool aodMode: false
    property real pixelScale: 1.0
    property string customFontPath: ""
    property string fallbackFontFamily: "sans-serif"

    readonly property string normalizedStyle: {
        const s = (root.clockStyle || "classic").trim().toLowerCase();
        if (s === "dynamic" || s === "small" || s === "overlap" || s === "inflate" || s === "puff" || s === "liquid" || s === "frosted")
            return s;
        return "classic";
    }

    readonly property real safeScale: Math.max(0.25, Math.min(3.0, root.pixelScale || 1.0))

    // Extract 4 clean digits safely
    readonly property string paddedHours: {
        const h = (root.hoursText || "00").trim();
        return h.length === 1 ? ("0" + h) : (h.length >= 2 ? h.slice(0, 2) : "00");
    }
    readonly property string paddedMinutes: {
        const m = (root.minutesText || "00").trim();
        return m.length === 1 ? ("0" + m) : (m.length >= 2 ? m.slice(0, 2) : "00");
    }
    readonly property string d0: paddedHours.charAt(0)
    readonly property string d1: paddedHours.charAt(1)
    readonly property string d2: paddedMinutes.charAt(0)
    readonly property string d3: paddedMinutes.charAt(1)

    // Bundled SIL OFL fonts resolved relative to module directory (works in repo checkout & /usr/share)
    readonly property url bundledFontDir: Qt.resolvedUrl("../../fonts/blazeos/")
    FontLoader {
        id: googleSansFlexLoader
        source: root.bundledFontDir + "GoogleSansFlex.ttf"
    }
    FontLoader {
        id: cherryBombLoader
        source: root.bundledFontDir + "CherryBombOne.ttf"
    }
    FontLoader {
        id: dynaPuffLoader
        source: root.bundledFontDir + "DynaPuff.ttf"
    }
    readonly property string resolvedCustomFontUrl: {
        const p = (root.customFontPath || "").trim();
        if (p.length === 0)
            return "";
        if (p.startsWith("file://"))
            return p;
        if (p.startsWith("/"))
            return "file://" + p;
        return "";
    }

    Loader {
        id: customFontHost
        active: root.resolvedCustomFontUrl.length > 0
        sourceComponent: FontLoader {
            source: root.resolvedCustomFontUrl
        }
    }

    readonly property bool customFontReady: customFontHost.active
        && customFontHost.item !== null
        && customFontHost.item.status === FontLoader.Ready
        && customFontHost.item.name.length > 0

    readonly property string flexFamily: root.customFontReady
        ? customFontHost.item.name
        : (googleSansFlexLoader.status === FontLoader.Ready && googleSansFlexLoader.name.length > 0
            ? googleSansFlexLoader.name
            : (root.fallbackFontFamily || "sans-serif"))

    readonly property string inflateFamily: root.customFontReady
        ? customFontHost.item.name
        : (cherryBombLoader.status === FontLoader.Ready && cherryBombLoader.name.length > 0
            ? cherryBombLoader.name
            : root.flexFamily)

    readonly property string puffFamily: root.customFontReady
        ? customFontHost.item.name
        : (dynaPuffLoader.status === FontLoader.Ready && dynaPuffLoader.name.length > 0
            ? dynaPuffLoader.name
            : root.inflateFamily)

    // Material You dynamic tonal palette derived from accentColor
    readonly property real baseHue: root.accentColor.hsvHue >= 0 ? root.accentColor.hsvHue : 0.56
    readonly property real baseSat: root.accentColor.hsvSaturation < 0.12 ? 0.08 : Math.max(0.28, Math.min(0.85, root.accentColor.hsvSaturation))
    readonly property bool isMonochrome: root.accentColor.hsvSaturation < 0.12

    // Two-tone Dynamic & Small palette (bright primary + deeper warm tonal shift)
    readonly property color tonePrimary: root.aodMode
        ? Qt.rgba(0.84, 0.86, 0.90, 0.72)
        : (root.isMonochrome ? "#F4F4F5" : Qt.hsva(root.baseHue, Math.min(0.76, root.baseSat * 0.85), 0.98, 1.0))
    readonly property color toneSecondary: root.aodMode
        ? Qt.rgba(0.68, 0.70, 0.75, 0.62)
        : (root.isMonochrome ? "#C8CCD4" : Qt.hsva((root.baseHue + 0.025) % 1.0, Math.min(0.92, root.baseSat * 1.08), 0.82, 1.0))

    // Number Overlap pastel-luminous tonal duo
    readonly property color overlapLight: root.aodMode
        ? Qt.rgba(0.86, 0.88, 0.92, 0.74)
        : (root.isMonochrome ? "#F1F5F9" : Qt.hsva(root.baseHue, Math.min(0.26, root.baseSat * 0.42), 0.97, 1.0))
    readonly property color overlapMid: root.aodMode
        ? Qt.rgba(0.72, 0.75, 0.80, 0.65)
        : (root.isMonochrome ? "#CBD5E1" : Qt.hsva((root.baseHue + 0.04) % 1.0, Math.min(0.38, root.baseSat * 0.58), 0.90, 1.0))

    // 4-tone Inflate & Puff balloon palette + contrasting outlines (inspired by Pixel Inflate)
    readonly property color balloonDeepFill: root.aodMode
        ? Qt.rgba(0.22, 0.25, 0.30, 0.75)
        : (root.isMonochrome ? "#334155" : Qt.hsva(root.baseHue, Math.min(0.78, root.baseSat * 1.05), 0.56, 1.0))
    readonly property color balloonPastelFill: root.aodMode
        ? Qt.rgba(0.80, 0.84, 0.90, 0.70)
        : (root.isMonochrome ? "#E2E8F0" : Qt.hsva((root.baseHue + 0.01) % 1.0, Math.min(0.28, root.baseSat * 0.42), 0.98, 1.0))
    readonly property color balloonSoftAltFill: root.aodMode
        ? Qt.rgba(0.70, 0.74, 0.82, 0.66)
        : (root.isMonochrome ? "#CBD5E1" : Qt.hsva((root.baseHue + 0.07) % 1.0, Math.min(0.36, root.baseSat * 0.52), 0.95, 1.0))
    readonly property color balloonSlateFill: root.aodMode
        ? Qt.rgba(0.36, 0.40, 0.48, 0.72)
        : (root.isMonochrome ? "#475569" : Qt.hsva((root.baseHue + 0.04) % 1.0, Math.min(0.55, root.baseSat * 0.75), 0.66, 1.0))
    readonly property color balloonDarkStroke: root.aodMode
        ? "#0B1220"
        : (root.isMonochrome ? "#0F172A" : Qt.hsva(root.baseHue, Math.min(0.85, root.baseSat * 1.12), 0.28, 1.0))
    readonly property color balloonLightStroke: root.aodMode
        ? Qt.rgba(0.88, 0.90, 0.94, 0.78)
        : "#F8FAFC"

    // Sizing per style
    implicitWidth: {
        if (root.normalizedStyle === "small")
            return Math.round(smallRow.implicitWidth + 16 * root.safeScale);
        if (root.normalizedStyle === "liquid" || root.normalizedStyle === "frosted")
            return Math.round(520 * root.safeScale);
        if (root.normalizedStyle === "classic")
            return 0;
        return Math.round(332 * root.safeScale);
    }
    implicitHeight: {
        if (root.normalizedStyle === "small")
            return Math.round(smallRow.implicitHeight + 12 * root.safeScale);
        if (root.normalizedStyle === "liquid" || root.normalizedStyle === "frosted")
            return Math.round(180 * root.safeScale);
        if (root.normalizedStyle === "classic")
            return 0;
        return Math.round(360 * root.safeScale);
    }

    // 24-angle unit circle offsets for silky-smooth circular outline strokes & die-cut masks
    readonly property var circleOffsets: [
        { dx:  1.000, dy:  0.000 },
        { dx:  0.966, dy:  0.259 },
        { dx:  0.866, dy:  0.500 },
        { dx:  0.707, dy:  0.707 },
        { dx:  0.500, dy:  0.866 },
        { dx:  0.259, dy:  0.966 },
        { dx:  0.000, dy:  1.000 },
        { dx: -0.259, dy:  0.966 },
        { dx: -0.500, dy:  0.866 },
        { dx: -0.707, dy:  0.707 },
        { dx: -0.866, dy:  0.500 },
        { dx: -0.966, dy:  0.259 },
        { dx: -1.000, dy:  0.000 },
        { dx: -0.966, dy: -0.259 },
        { dx: -0.866, dy: -0.500 },
        { dx: -0.707, dy: -0.707 },
        { dx: -0.500, dy: -0.866 },
        { dx: -0.259, dy: -0.966 },
        { dx:  0.000, dy: -1.000 },
        { dx:  0.259, dy: -0.966 },
        { dx:  0.500, dy: -0.866 },
        { dx:  0.707, dy: -0.707 },
        { dx:  0.866, dy: -0.500 },
        { dx:  0.966, dy: -0.259 }
    ]

    // Reusable thick sticker-outlined balloon digit (2x supersampled + 4x MSAA for crisp edges)
    component OutlinedBalloonDigit: Item {
        id: bDigit
        property string glyph: "0"
        property string fontFamily: root.inflateFamily
        property real glyphSize: 185 * root.safeScale
        property var varAxes: ({})
        property color fillColor: "#FFFFFF"
        property color strokeColor: "#0F172A"
        property real strokeRadius: 6.5 * root.safeScale
        property real tiltAngle: 0

        width: Math.round(212 * root.safeScale)
        height: Math.round(212 * root.safeScale)
        rotation: bDigit.tiltAngle
        transformOrigin: Item.Center
        antialiasing: true
        layer.enabled: true
        layer.smooth: true
        layer.samples: 4
        layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

        Repeater {
            model: root.circleOffsets
            delegate: Text {
                id: ringText
                required property var modelData
                anchors.centerIn: parent
                anchors.horizontalCenterOffset: ringText.modelData.dx * bDigit.strokeRadius
                anchors.verticalCenterOffset: ringText.modelData.dy * bDigit.strokeRadius
                text: bDigit.glyph
                color: bDigit.strokeColor
                font.family: bDigit.fontFamily
                font.pixelSize: bDigit.glyphSize
                font.bold: true
                font.variableAxes: bDigit.varAxes
                renderType: Text.QtRendering
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                antialiasing: true
            }
        }

        Text {
            anchors.centerIn: parent
            text: bDigit.glyph
            color: bDigit.fillColor
            font.family: bDigit.fontFamily
            font.pixelSize: bDigit.glyphSize
            font.bold: true
            font.variableAxes: bDigit.varAxes
            renderType: Text.QtRendering
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            antialiasing: true
        }
    }

    // Reusable bold geometric digit for Dynamic & Overlap
    component FlexDigit: Text {
        id: fDigit
        property real roundAxis: 35
        property real widthAxis: 110
        font.family: root.flexFamily
        font.pixelSize: Math.round(210 * root.safeScale)
        font.weight: Font.Black
        font.bold: true
        font.variableAxes: root.customFontReady
            ? ({})
            : ({ "wght": 1000, "ROND": fDigit.roundAxis, "wdth": fDigit.widthAxis })
        renderType: Text.QtRendering
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        antialiasing: true
    }

    // =========================================================================
    // 1. DYNAMIC (2x2 Bold Tilted Two-Tone Material You)
    // =========================================================================
    Item {
        id: dynamicView
        anchors.fill: parent
        visible: root.normalizedStyle === "dynamic"

        Item {
            id: dynamicContent
            anchors.fill: parent
            layer.enabled: dynamicView.visible
            layer.smooth: true
            layer.samples: 4
            layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))
            layer.effect: MultiEffect {
                shadowEnabled: !root.aodMode
                shadowBlur: 0.45
                shadowColor: Qt.rgba(0, 0, 0, 0.32)
                shadowVerticalOffset: Math.round(6 * root.safeScale)
                shadowHorizontalOffset: 0
            }

            FlexDigit {
                x: Math.round(8 * root.safeScale)
                y: Math.round(-6 * root.safeScale)
                width: Math.round(176 * root.safeScale)
                height: Math.round(196 * root.safeScale)
                text: root.d0
                color: root.tonePrimary
                roundAxis: 35
                widthAxis: 112
                rotation: -5
                z: 1
            }
            FlexDigit {
                x: Math.round(146 * root.safeScale)
                y: Math.round(-2 * root.safeScale)
                width: Math.round(176 * root.safeScale)
                height: Math.round(196 * root.safeScale)
                text: root.d1
                color: root.toneSecondary
                roundAxis: 35
                widthAxis: 112
                rotation: 4
                z: 2
            }
            FlexDigit {
                x: Math.round(12 * root.safeScale)
                y: Math.round(156 * root.safeScale)
                width: Math.round(176 * root.safeScale)
                height: Math.round(196 * root.safeScale)
                text: root.d2
                color: root.toneSecondary
                roundAxis: 35
                widthAxis: 112
                rotation: 4
                z: 3
            }
            FlexDigit {
                x: Math.round(148 * root.safeScale)
                y: Math.round(152 * root.safeScale)
                width: Math.round(176 * root.safeScale)
                height: Math.round(196 * root.safeScale)
                text: root.d3
                color: root.tonePrimary
                roundAxis: 35
                widthAxis: 112
                rotation: -5
                z: 4
            }
        }

        // Compact AM/PM pill in 12h mode
        Rectangle {
            visible: root.amPmText.length > 0
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: Math.round(6 * root.safeScale)
            anchors.bottomMargin: Math.round(6 * root.safeScale)
            radius: Math.round(10 * root.safeScale)
            color: Qt.rgba(0, 0, 0, 0.36)
            implicitWidth: dynAmPm.implicitWidth + Math.round(14 * root.safeScale)
            implicitHeight: dynAmPm.implicitHeight + Math.round(6 * root.safeScale)

            Text {
                id: dynAmPm
                anchors.centerIn: parent
                text: root.amPmText
                color: root.tonePrimary
                font.family: root.flexFamily
                font.pixelSize: Math.max(11, Math.round(18 * root.safeScale))
                font.weight: Font.Bold
            }
        }
    }

    // =========================================================================
    // 2. SMALL (Compact Horizontal Bold Tilted)
    // =========================================================================
    Row {
        id: smallRow
        anchors.centerIn: parent
        visible: root.normalizedStyle === "small"
        spacing: Math.round(-4 * root.safeScale)
        layer.enabled: visible
        layer.smooth: true
        layer.samples: 4
        layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))
        layer.effect: MultiEffect {
            shadowEnabled: !root.aodMode
            shadowBlur: 0.35
            shadowColor: Qt.rgba(0, 0, 0, 0.30)
            shadowVerticalOffset: Math.round(3 * root.safeScale)
        }

        FlexDigit {
            text: root.d0
            color: root.tonePrimary
            font.pixelSize: Math.round(82 * root.safeScale)
            roundAxis: 35
            widthAxis: 112
            rotation: -3
        }
        FlexDigit {
            text: root.d1
            color: root.toneSecondary
            font.pixelSize: Math.round(82 * root.safeScale)
            roundAxis: 35
            widthAxis: 112
            rotation: 3
        }
        FlexDigit {
            text: ":"
            color: root.toneSecondary
            font.pixelSize: Math.round(74 * root.safeScale)
            roundAxis: 100
            widthAxis: 100
            y: Math.round(-4 * root.safeScale)
        }
        FlexDigit {
            text: root.d2
            color: root.tonePrimary
            font.pixelSize: Math.round(82 * root.safeScale)
            roundAxis: 35
            widthAxis: 112
            rotation: -3
        }
        FlexDigit {
            text: root.d3
            color: root.toneSecondary
            font.pixelSize: Math.round(82 * root.safeScale)
            roundAxis: 35
            widthAxis: 112
            rotation: 3
        }
        Text {
            visible: root.amPmText.length > 0
            text: " " + root.amPmText
            color: root.tonePrimary
            font.family: root.flexFamily
            font.pixelSize: Math.max(12, Math.round(24 * root.safeScale))
            font.weight: Font.Bold
            y: Math.round(46 * root.safeScale)
        }
    }

    // =========================================================================
    // 3. NUMBER OVERLAP (2x2 Ultra-Bold Die-Cut using pure Qt6 MultiEffect)
    // Loaded lazily via Loader so live dynamic->overlap transitions always bind
    // fresh MultiEffect mask textures and non-overlap styles pay 0 mask RAM.
    // =========================================================================
    Loader {
        id: overlapLoader
        anchors.fill: parent
        active: root.normalizedStyle === "overlap"
        visible: active
        sourceComponent: Item {
            id: overlapView
            anchors.fill: parent

            readonly property real cellW: Math.round(216 * root.safeScale)
            readonly property real cellH: Math.round(216 * root.safeScale)
            readonly property real col0X: Math.round(10 * root.safeScale)
            readonly property real col1X: Math.round(112 * root.safeScale)
            readonly property real row0Y: Math.round(-4 * root.safeScale)
            readonly property real row1Y: Math.round(138 * root.safeScale)
            readonly property real cutRadius: Math.max(2.5, 6.8 * root.safeScale)
            readonly property real glyphPx: Math.round(218 * root.safeScale)

            // Layer 0 (d0 top-left) — cut out by d1, d2, d3
            Item {
                id: ovL0Src
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                FlexDigit {
                    x: overlapView.col0X
                    y: overlapView.row0Y
                    width: overlapView.cellW
                    height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx
                    roundAxis: 100
                    widthAxis: 108
                    text: root.d0
                    color: root.overlapLight
                }
            }
            Item {
                id: ovL0Mask
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                Repeater {
                    model: root.circleOffsets
                    delegate: Item {
                        id: m0
                        required property var modelData
                        anchors.fill: parent
                        FlexDigit {
                            x: overlapView.col1X + m0.modelData.dx * overlapView.cutRadius
                            y: overlapView.row0Y + m0.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d1; color: "#000000"
                        }
                        FlexDigit {
                            x: overlapView.col0X + m0.modelData.dx * overlapView.cutRadius
                            y: overlapView.row1Y + m0.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d2; color: "#000000"
                        }
                        FlexDigit {
                            x: overlapView.col1X + m0.modelData.dx * overlapView.cutRadius
                            y: overlapView.row1Y + m0.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d3; color: "#000000"
                        }
                    }
                }
            }
            MultiEffect {
                anchors.fill: parent
                source: ovL0Src
                maskEnabled: true
                maskSource: ovL0Mask
                maskInverted: true
                maskThresholdMin: 0.45
                maskSpreadAtMin: 0.15
                z: 0
            }

            // Layer 1 (d1 top-right) — cut out by d2, d3
            Item {
                id: ovL1Src
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                FlexDigit {
                    x: overlapView.col1X
                    y: overlapView.row0Y
                    width: overlapView.cellW
                    height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx
                    roundAxis: 100
                    widthAxis: 108
                    text: root.d1
                    color: root.overlapMid
                }
            }
            Item {
                id: ovL1Mask
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                Repeater {
                    model: root.circleOffsets
                    delegate: Item {
                        id: m1
                        required property var modelData
                        anchors.fill: parent
                        FlexDigit {
                            x: overlapView.col0X + m1.modelData.dx * overlapView.cutRadius
                            y: overlapView.row1Y + m1.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d2; color: "#000000"
                        }
                        FlexDigit {
                            x: overlapView.col1X + m1.modelData.dx * overlapView.cutRadius
                            y: overlapView.row1Y + m1.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d3; color: "#000000"
                        }
                    }
                }
            }
            MultiEffect {
                anchors.fill: parent
                source: ovL1Src
                maskEnabled: true
                maskSource: ovL1Mask
                maskInverted: true
                maskThresholdMin: 0.45
                maskSpreadAtMin: 0.15
                z: 1
            }

            // Layer 2 (d2 bottom-left) — cut out by d3
            Item {
                id: ovL2Src
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                FlexDigit {
                    x: overlapView.col0X
                    y: overlapView.row1Y
                    width: overlapView.cellW
                    height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx
                    roundAxis: 100
                    widthAxis: 108
                    text: root.d2
                    color: root.overlapMid
                }
            }
            Item {
                id: ovL2Mask
                anchors.fill: parent
                visible: false
                layer.enabled: true
                layer.smooth: true
                layer.samples: 4
                layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

                Repeater {
                    model: root.circleOffsets
                    delegate: Item {
                        id: m2
                        required property var modelData
                        anchors.fill: parent
                        FlexDigit {
                            x: overlapView.col1X + m2.modelData.dx * overlapView.cutRadius
                            y: overlapView.row1Y + m2.modelData.dy * overlapView.cutRadius
                            width: overlapView.cellW; height: overlapView.cellH
                            font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                            text: root.d3; color: "#000000"
                        }
                    }
                }
            }
            MultiEffect {
                anchors.fill: parent
                source: ovL2Src
                maskEnabled: true
                maskSource: ovL2Mask
                maskInverted: true
                maskThresholdMin: 0.45
                maskSpreadAtMin: 0.15
                z: 2
            }

            // Layer 3 (d3 bottom-right) — top foreground digit
            FlexDigit {
                x: overlapView.col1X
                y: overlapView.row1Y
                width: overlapView.cellW
                height: overlapView.cellH
                font.pixelSize: overlapView.glyphPx
                roundAxis: 100
                widthAxis: 108
                text: root.d3
                color: root.overlapLight
                z: 3
            }

            Rectangle {
                visible: root.amPmText.length > 0
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.rightMargin: Math.round(6 * root.safeScale)
                anchors.bottomMargin: Math.round(6 * root.safeScale)
                radius: Math.round(10 * root.safeScale)
                color: Qt.rgba(0, 0, 0, 0.40)
                implicitWidth: ovAmPm.implicitWidth + Math.round(14 * root.safeScale)
                implicitHeight: ovAmPm.implicitHeight + Math.round(6 * root.safeScale)
                z: 4

                Text {
                    id: ovAmPm
                    anchors.centerIn: parent
                    text: root.amPmText
                    color: root.overlapLight
                    font.family: root.flexFamily
                    font.pixelSize: Math.max(11, Math.round(18 * root.safeScale))
                    font.weight: Font.Bold
                }
            }
        }
    }

    // =========================================================================
    // 4. INFLATE (2x2 Puffy Balloon — Cherry Bomb One, 4-Tone + Thick Outlines)
    // =========================================================================
    Item {
        id: inflateView
        anchors.fill: parent
        visible: root.normalizedStyle === "inflate"

        OutlinedBalloonDigit {
            x: Math.round(10 * root.safeScale)
            y: Math.round(0 * root.safeScale)
            glyph: root.d0
            fontFamily: root.inflateFamily
            glyphSize: Math.round(188 * root.safeScale)
            fillColor: root.balloonDeepFill
            strokeColor: root.balloonLightStroke
            strokeRadius: Math.max(2.2, 6.4 * root.safeScale)
            tiltAngle: -6
            z: 1
        }
        OutlinedBalloonDigit {
            x: Math.round(108 * root.safeScale)
            y: Math.round(2 * root.safeScale)
            glyph: root.d1
            fontFamily: root.inflateFamily
            glyphSize: Math.round(188 * root.safeScale)
            fillColor: root.balloonPastelFill
            strokeColor: root.balloonDarkStroke
            strokeRadius: Math.max(2.2, 6.4 * root.safeScale)
            tiltAngle: 6
            z: 2
        }
        OutlinedBalloonDigit {
            x: Math.round(12 * root.safeScale)
            y: Math.round(132 * root.safeScale)
            glyph: root.d2
            fontFamily: root.inflateFamily
            glyphSize: Math.round(188 * root.safeScale)
            fillColor: root.balloonSoftAltFill
            strokeColor: root.balloonDarkStroke
            strokeRadius: Math.max(2.2, 6.4 * root.safeScale)
            tiltAngle: -4
            z: 3
        }
        OutlinedBalloonDigit {
            x: Math.round(108 * root.safeScale)
            y: Math.round(134 * root.safeScale)
            glyph: root.d3
            fontFamily: root.inflateFamily
            glyphSize: Math.round(188 * root.safeScale)
            fillColor: root.balloonSlateFill
            strokeColor: root.balloonLightStroke
            strokeRadius: Math.max(2.2, 6.4 * root.safeScale)
            tiltAngle: 7
            z: 4
        }

        Rectangle {
            visible: root.amPmText.length > 0
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: Math.round(6 * root.safeScale)
            anchors.bottomMargin: Math.round(4 * root.safeScale)
            radius: Math.round(10 * root.safeScale)
            color: root.balloonDarkStroke
            border.width: Math.max(1, Math.round(2 * root.safeScale))
            border.color: root.balloonLightStroke
            implicitWidth: infAmPm.implicitWidth + Math.round(14 * root.safeScale)
            implicitHeight: infAmPm.implicitHeight + Math.round(6 * root.safeScale)
            z: 5

            Text {
                id: infAmPm
                anchors.centerIn: parent
                text: root.amPmText
                color: root.balloonLightStroke
                font.family: root.inflateFamily
                font.pixelSize: Math.max(11, Math.round(18 * root.safeScale))
                font.bold: true
            }
        }
    }

    // =========================================================================
    // 5. PUFF (6th Style — Variable DynaPuff Bouncy Balloon, 4-Tone + Outlines)
    // =========================================================================
    Item {
        id: puffView
        anchors.fill: parent
        visible: root.normalizedStyle === "puff"

        readonly property var puffAxes: root.customFontReady ? ({}) : ({ "wght": 700, "wdth": 100 })

        OutlinedBalloonDigit {
            x: Math.round(10 * root.safeScale)
            y: Math.round(2 * root.safeScale)
            glyph: root.d0
            fontFamily: root.puffFamily
            glyphSize: Math.round(186 * root.safeScale)
            varAxes: puffView.puffAxes
            fillColor: root.balloonPastelFill
            strokeColor: root.balloonDarkStroke
            strokeRadius: Math.max(2.0, 5.8 * root.safeScale)
            tiltAngle: -5
            z: 1
        }
        OutlinedBalloonDigit {
            x: Math.round(110 * root.safeScale)
            y: Math.round(0 * root.safeScale)
            glyph: root.d1
            fontFamily: root.puffFamily
            glyphSize: Math.round(186 * root.safeScale)
            varAxes: puffView.puffAxes
            fillColor: root.balloonDeepFill
            strokeColor: root.balloonLightStroke
            strokeRadius: Math.max(2.0, 5.8 * root.safeScale)
            tiltAngle: 5
            z: 2
        }
        OutlinedBalloonDigit {
            x: Math.round(14 * root.safeScale)
            y: Math.round(134 * root.safeScale)
            glyph: root.d2
            fontFamily: root.puffFamily
            glyphSize: Math.round(186 * root.safeScale)
            varAxes: puffView.puffAxes
            fillColor: root.balloonSlateFill
            strokeColor: root.balloonLightStroke
            strokeRadius: Math.max(2.0, 5.8 * root.safeScale)
            tiltAngle: -3
            z: 3
        }
        OutlinedBalloonDigit {
            x: Math.round(110 * root.safeScale)
            y: Math.round(136 * root.safeScale)
            glyph: root.d3
            fontFamily: root.puffFamily
            glyphSize: Math.round(186 * root.safeScale)
            varAxes: puffView.puffAxes
            fillColor: root.balloonSoftAltFill
            strokeColor: root.balloonDarkStroke
            strokeRadius: Math.max(2.0, 5.8 * root.safeScale)
            tiltAngle: 6
            z: 4
        }

        Rectangle {
            visible: root.amPmText.length > 0
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: Math.round(6 * root.safeScale)
            anchors.bottomMargin: Math.round(4 * root.safeScale)
            radius: Math.round(10 * root.safeScale)
            color: root.balloonDarkStroke
            border.width: Math.max(1, Math.round(2 * root.safeScale))
            border.color: root.balloonLightStroke
            implicitWidth: puffAmPm.implicitWidth + Math.round(14 * root.safeScale)
            implicitHeight: puffAmPm.implicitHeight + Math.round(6 * root.safeScale)
            z: 5

            Text {
                id: puffAmPm
                anchors.centerIn: parent
                text: root.amPmText
                color: root.balloonLightStroke
                font.family: root.puffFamily
                font.pixelSize: Math.max(11, Math.round(18 * root.safeScale))
                font.bold: true
                renderType: Text.QtRendering
            }
        }
    }

    // =========================================================================
    // 6. LIQUID GLASS (macOS Liquid Glass Translucent Specular Numerals)
    // =========================================================================
    Item {
        id: liquidView
        anchors.fill: parent
        visible: root.normalizedStyle === "liquid"

        readonly property string clockText: root.d0 + root.d1 + ":" + root.d2 + root.d3

        // High-DPI vector glyph mask
        Item {
            id: liquidMask
            anchors.fill: parent
            visible: false
            layer.enabled: liquidView.visible
            layer.smooth: true
            layer.samples: 4
            layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

            Text {
                anchors.centerIn: parent
                text: liquidView.clockText
                color: "#FFFFFF"
                font.family: root.flexFamily
                font.pixelSize: Math.round(152 * root.safeScale)
                font.weight: Font.Bold
                font.variableAxes: root.customFontReady
                    ? ({})
                    : ({ "wght": 780, "ROND": 18, "wdth": 112 })
                renderType: Text.QtRendering
                antialiasing: true
            }
        }

        // Top-left specular refraction rim (offset -1.5px, -1.5px)
        Item {
            id: liquidRimSrc
            anchors.fill: parent
            visible: false
            layer.enabled: liquidView.visible
            layer.smooth: true
            layer.samples: 4
            layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

            Text {
                anchors.centerIn: parent
                anchors.horizontalCenterOffset: -1.5 * root.safeScale
                anchors.verticalCenterOffset: -1.5 * root.safeScale
                text: liquidView.clockText
                color: Qt.rgba(1, 1, 1, root.aodMode ? 0.55 : 0.88)
                font.family: root.flexFamily
                font.pixelSize: Math.round(152 * root.safeScale)
                font.weight: Font.Bold
                font.variableAxes: root.customFontReady
                    ? ({})
                    : ({ "wght": 780, "ROND": 18, "wdth": 112 })
                renderType: Text.QtRendering
                antialiasing: true
            }
        }

        // Translucent liquid glass body gradient
        Rectangle {
            id: liquidGradientBody
            anchors.fill: parent
            visible: false
            layer.enabled: liquidView.visible
            layer.smooth: true
            gradient: Gradient {
                orientation: Gradient.Vertical
                GradientStop { position: 0.0; color: Qt.rgba(1.0, 1.0, 1.0, root.aodMode ? 0.35 : 0.62) }
                GradientStop { position: 0.45; color: Qt.rgba(0.84, 0.91, 1.0, root.aodMode ? 0.20 : 0.34) }
                GradientStop { position: 1.0; color: Qt.rgba(0.72, 0.84, 0.98, root.aodMode ? 0.28 : 0.50) }
            }
        }

        // Specular bevel highlight behind body
        MultiEffect {
            anchors.fill: parent
            source: liquidRimSrc
            maskEnabled: true
            maskSource: liquidMask
            maskInverted: false
            opacity: 0.92
            z: 1
        }

        // Masked liquid glass body + soft ambient refraction shadow
        MultiEffect {
            anchors.fill: parent
            source: liquidGradientBody
            maskEnabled: true
            maskSource: liquidMask
            shadowEnabled: !root.aodMode
            shadowBlur: 0.55
            shadowColor: Qt.rgba(0.05, 0.10, 0.20, 0.38)
            shadowVerticalOffset: Math.round(4 * root.safeScale)
            z: 2
        }

        Rectangle {
            visible: root.amPmText.length > 0
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: Math.round(8 * root.safeScale)
            anchors.bottomMargin: Math.round(8 * root.safeScale)
            radius: Math.round(10 * root.safeScale)
            color: Qt.rgba(1, 1, 1, 0.18)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.45)
            implicitWidth: liqAmPm.implicitWidth + Math.round(14 * root.safeScale)
            implicitHeight: liqAmPm.implicitHeight + Math.round(6 * root.safeScale)
            z: 3

            Text {
                id: liqAmPm
                anchors.centerIn: parent
                text: root.amPmText
                color: "#FFFFFF"
                font.family: root.flexFamily
                font.pixelSize: Math.max(11, Math.round(16 * root.safeScale))
                font.bold: true
                renderType: Text.QtRendering
            }
        }
    }

    // =========================================================================
    // 7. FROSTED GLASS (macOS Frosted Translucent Luminous Numerals)
    // =========================================================================
    Item {
        id: frostedView
        anchors.fill: parent
        visible: root.normalizedStyle === "frosted"

        readonly property string clockText: root.d0 + root.d1 + ":" + root.d2 + root.d3

        Item {
            id: frostedMask
            anchors.fill: parent
            visible: false
            layer.enabled: frostedView.visible
            layer.smooth: true
            layer.samples: 4
            layer.textureSize: Qt.size(Math.max(1, Math.round(width * 2)), Math.max(1, Math.round(height * 2)))

            Text {
                anchors.centerIn: parent
                text: frostedView.clockText
                color: "#FFFFFF"
                font.family: root.flexFamily
                font.pixelSize: Math.round(150 * root.safeScale)
                font.weight: Font.DemiBold
                font.variableAxes: root.customFontReady
                    ? ({})
                    : ({ "wght": 660, "ROND": 28, "wdth": 108 })
                renderType: Text.QtRendering
                antialiasing: true
            }
        }

        Rectangle {
            id: frostedGradientBody
            anchors.fill: parent
            visible: false
            layer.enabled: frostedView.visible
            layer.smooth: true
            gradient: Gradient {
                orientation: Gradient.Vertical
                GradientStop { position: 0.0; color: Qt.rgba(1.0, 1.0, 1.0, root.aodMode ? 0.60 : 0.94) }
                GradientStop { position: 0.55; color: Qt.rgba(0.86, 0.92, 1.0, root.aodMode ? 0.44 : 0.72) }
                GradientStop { position: 1.0; color: Qt.rgba(0.94, 0.97, 1.0, root.aodMode ? 0.52 : 0.84) }
            }
        }

        MultiEffect {
            anchors.fill: parent
            source: frostedGradientBody
            maskEnabled: true
            maskSource: frostedMask
            shadowEnabled: !root.aodMode
            shadowBlur: 0.70
            shadowColor: Qt.rgba(0.06, 0.12, 0.24, 0.30)
            shadowVerticalOffset: Math.round(3 * root.safeScale)
        }

        Rectangle {
            visible: root.amPmText.length > 0
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: Math.round(8 * root.safeScale)
            anchors.bottomMargin: Math.round(8 * root.safeScale)
            radius: Math.round(10 * root.safeScale)
            color: Qt.rgba(1, 1, 1, 0.22)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.48)
            implicitWidth: frAmPm.implicitWidth + Math.round(14 * root.safeScale)
            implicitHeight: frAmPm.implicitHeight + Math.round(6 * root.safeScale)

            Text {
                id: frAmPm
                anchors.centerIn: parent
                text: root.amPmText
                color: "#FFFFFF"
                font.family: root.flexFamily
                font.pixelSize: Math.max(11, Math.round(16 * root.safeScale))
                font.bold: true
                renderType: Text.QtRendering
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Effects

/**
 * BlazeOS Unified Lock Screen & SDDM Clock Component.
 * Pure Qt6 (QtQuick + QtQuick.Effects + precompiled Qt6 RHI .qsb shaders) —
 * shared identically by Pixie SDDM, blaze-lock, ii-p3drovfx, end4-pC, and Caelestia.
 *
 * Rendering quality architecture:
 * - Analytical GPU vector Bezier glyph rendering (Text.CurveRendering) across all styles
 *   eliminates 64px SDF upscaling & stair-stepping at any display scale / DPR.
 * - Precompiled Qt6 RHI shaders (.frag.qsb):
 *   * liquid_glass.frag.qsb : True macOS Tahoe optical Liquid Glass (3D Scharr bevel normals,
 *     Snell live-wallpaper refraction, RGB chromatic dispersion, Fresnel specular rim & caustics).
 *   * frosted_glass.frag.qsb: True macOS Sonoma/Sequoia Frosted Glass (wide Gaussian blurred
 *     live wallpaper, vibrancy saturation/luminance lift, tactile micro-grain & luminous sheen).
 *   * balloon_outline.frag.qsb & diecut_mask.frag.qsb: Single-glyph GPU sticker outlines and
 *     die-cut knockouts (zero jagged MultiEffect threshold cutoffs, 25x lower GPU node count).
 * - Bundled typography is 100% SIL OFL 1.1 (Google Sans Flex, Cherry Bomb One, DynaPuff).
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
    // Optional live wallpaper / background Item behind the clock for genuine Liquid/Frosted optical refraction & blur
    property Item backdropSourceItem: null

    readonly property bool useGpuShaders: GraphicsInfo.api !== GraphicsInfo.Software
    readonly property real dpr: Math.max(1.0, Screen.devicePixelRatio || 1.0)
    readonly property url shaderDir: Qt.resolvedUrl("shaders/")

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
            return Math.round(580 * root.safeScale);
        if (root.normalizedStyle === "classic")
            return 0;
        return Math.round(332 * root.safeScale);
    }
    implicitHeight: {
        if (root.normalizedStyle === "small")
            return Math.round(smallRow.implicitHeight + 12 * root.safeScale);
        if (root.normalizedStyle === "liquid" || root.normalizedStyle === "frosted")
            return Math.round(216 * root.safeScale);
        if (root.normalizedStyle === "classic")
            return 0;
        return Math.round(360 * root.safeScale);
    }

    // Reusable bold geometric digit for Dynamic, Small & Overlap — pure CurveRendering GPU Bezier edges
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
        renderType: Text.CurveRendering
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        antialiasing: true
    }

    // Single-glyph GPU sticker-outlined balloon digit (replaces 25x Text nodes with 1 crisp CurveRendering + shader)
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

        width: Math.round(216 * root.safeScale)
        height: Math.round(216 * root.safeScale)
        rotation: bDigit.tiltAngle
        transformOrigin: Item.Center
        antialiasing: true

        Item {
            id: bGlyphHolder
            anchors.fill: parent
            visible: root.useGpuShaders

            Text {
                anchors.centerIn: parent
                text: bDigit.glyph
                color: "#FFFFFF"
                font.family: bDigit.fontFamily
                font.pixelSize: bDigit.glyphSize
                font.bold: true
                font.variableAxes: bDigit.varAxes
                renderType: Text.CurveRendering
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                antialiasing: true
            }
        }

        ShaderEffectSource {
            id: bGlyphTex
            anchors.fill: parent
            visible: false
            sourceItem: bGlyphHolder
            hideSource: true
            live: bDigit.visible && root.useGpuShaders
            smooth: true
            textureSize: Qt.size(
                Math.max(1, Math.ceil(bDigit.width * root.dpr)),
                Math.max(1, Math.ceil(bDigit.height * root.dpr))
            )
        }

        ShaderEffect {
            anchors.fill: parent
            visible: root.useGpuShaders
            smooth: true
            property variant glyphTex: bGlyphTex
            property size texSize: Qt.size(
                Math.max(1, bDigit.width * root.dpr),
                Math.max(1, bDigit.height * root.dpr)
            )
            property real strokeRadius: bDigit.strokeRadius * root.dpr
            property color fillColor: bDigit.fillColor
            property color strokeColor: bDigit.strokeColor
            fragmentShader: root.shaderDir + "balloon_outline.frag.qsb"
        }

        // Software fallback when GPU RHI shaders are unavailable
        Text {
            visible: !root.useGpuShaders
            anchors.centerIn: parent
            text: bDigit.glyph
            color: bDigit.fillColor
            style: Text.Outline
            styleColor: bDigit.strokeColor
            font.family: bDigit.fontFamily
            font.pixelSize: bDigit.glyphSize
            font.bold: true
            font.variableAxes: bDigit.varAxes
            renderType: Text.CurveRendering
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            antialiasing: true
        }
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
            // Native 1:1 physical DPR layer ONLY for drop shadow (no un-mipmapped 2x FBO downscale!)
            layer.enabled: dynamicView.visible && !root.aodMode
            layer.smooth: true
            layer.effect: MultiEffect {
                shadowEnabled: true
                shadowBlur: 0.45
                shadowColor: Qt.rgba(0, 0, 0, 0.34)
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
                renderType: Text.CurveRendering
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
        layer.enabled: visible && !root.aodMode
        layer.smooth: true
        layer.effect: MultiEffect {
            shadowEnabled: true
            shadowBlur: 0.35
            shadowColor: Qt.rgba(0, 0, 0, 0.32)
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
            renderType: Text.CurveRendering
            y: Math.round(46 * root.safeScale)
        }
    }

    // =========================================================================
    // 3. NUMBER OVERLAP (2x2 Ultra-Bold Die-Cut using GPU diecut_mask.frag.qsb)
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
            readonly property size physSize: Qt.size(
                Math.max(1, Math.ceil(overlapView.width * root.dpr)),
                Math.max(1, Math.ceil(overlapView.height * root.dpr))
            )

            // Layer 0 (d0 top-left) — cleanly die-cut by d1, d2, d3
            Item {
                id: ovL0SrcItem
                anchors.fill: parent
                FlexDigit {
                    x: overlapView.col0X; y: overlapView.row0Y
                    width: overlapView.cellW; height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                    text: root.d0; color: root.overlapLight
                }
            }
            Item {
                id: ovL0CutItem
                anchors.fill: parent
                visible: root.useGpuShaders
                FlexDigit { x: overlapView.col1X; y: overlapView.row0Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d1; color: "#FFFFFF" }
                FlexDigit { x: overlapView.col0X; y: overlapView.row1Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d2; color: "#FFFFFF" }
                FlexDigit { x: overlapView.col1X; y: overlapView.row1Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d3; color: "#FFFFFF" }
            }
            ShaderEffectSource { id: ovL0SrcTex; anchors.fill: parent; visible: false; sourceItem: ovL0SrcItem; hideSource: root.useGpuShaders; smooth: true; textureSize: overlapView.physSize }
            ShaderEffectSource { id: ovL0CutTex; anchors.fill: parent; visible: false; sourceItem: ovL0CutItem; hideSource: true; smooth: true; textureSize: overlapView.physSize }
            ShaderEffect {
                anchors.fill: parent
                visible: root.useGpuShaders
                smooth: true
                property variant srcTex: ovL0SrcTex
                property variant cutterTex: ovL0CutTex
                property size texSize: overlapView.physSize
                property real cutRadius: overlapView.cutRadius * root.dpr
                fragmentShader: root.shaderDir + "diecut_mask.frag.qsb"
                z: 0
            }

            // Layer 1 (d1 top-right) — cleanly die-cut by d2, d3
            Item {
                id: ovL1SrcItem
                anchors.fill: parent
                FlexDigit {
                    x: overlapView.col1X; y: overlapView.row0Y
                    width: overlapView.cellW; height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                    text: root.d1; color: root.overlapMid
                }
            }
            Item {
                id: ovL1CutItem
                anchors.fill: parent
                visible: root.useGpuShaders
                FlexDigit { x: overlapView.col0X; y: overlapView.row1Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d2; color: "#FFFFFF" }
                FlexDigit { x: overlapView.col1X; y: overlapView.row1Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d3; color: "#FFFFFF" }
            }
            ShaderEffectSource { id: ovL1SrcTex; anchors.fill: parent; visible: false; sourceItem: ovL1SrcItem; hideSource: root.useGpuShaders; smooth: true; textureSize: overlapView.physSize }
            ShaderEffectSource { id: ovL1CutTex; anchors.fill: parent; visible: false; sourceItem: ovL1CutItem; hideSource: true; smooth: true; textureSize: overlapView.physSize }
            ShaderEffect {
                anchors.fill: parent
                visible: root.useGpuShaders
                smooth: true
                property variant srcTex: ovL1SrcTex
                property variant cutterTex: ovL1CutTex
                property size texSize: overlapView.physSize
                property real cutRadius: overlapView.cutRadius * root.dpr
                fragmentShader: root.shaderDir + "diecut_mask.frag.qsb"
                z: 1
            }

            // Layer 2 (d2 bottom-left) — cleanly die-cut by d3
            Item {
                id: ovL2SrcItem
                anchors.fill: parent
                FlexDigit {
                    x: overlapView.col0X; y: overlapView.row1Y
                    width: overlapView.cellW; height: overlapView.cellH
                    font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108
                    text: root.d2; color: root.overlapMid
                }
            }
            Item {
                id: ovL2CutItem
                anchors.fill: parent
                visible: root.useGpuShaders
                FlexDigit { x: overlapView.col1X; y: overlapView.row1Y; width: overlapView.cellW; height: overlapView.cellH; font.pixelSize: overlapView.glyphPx; roundAxis: 100; widthAxis: 108; text: root.d3; color: "#FFFFFF" }
            }
            ShaderEffectSource { id: ovL2SrcTex; anchors.fill: parent; visible: false; sourceItem: ovL2SrcItem; hideSource: root.useGpuShaders; smooth: true; textureSize: overlapView.physSize }
            ShaderEffectSource { id: ovL2CutTex; anchors.fill: parent; visible: false; sourceItem: ovL2CutItem; hideSource: true; smooth: true; textureSize: overlapView.physSize }
            ShaderEffect {
                anchors.fill: parent
                visible: root.useGpuShaders
                smooth: true
                property variant srcTex: ovL2SrcTex
                property variant cutterTex: ovL2CutTex
                property size texSize: overlapView.physSize
                property real cutRadius: overlapView.cutRadius * root.dpr
                fragmentShader: root.shaderDir + "diecut_mask.frag.qsb"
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
                    renderType: Text.CurveRendering
                }
            }
        }
    }

    // =========================================================================
    // 4. INFLATE (2x2 Puffy Balloon — Cherry Bomb One, 4-Tone + GPU Outlines)
    // =========================================================================
    Item {
        id: inflateView
        anchors.fill: parent
        visible: root.normalizedStyle === "inflate"

        OutlinedBalloonDigit {
            x: Math.round(8 * root.safeScale)
            y: Math.round(-2 * root.safeScale)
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
            x: Math.round(106 * root.safeScale)
            y: Math.round(0 * root.safeScale)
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
            x: Math.round(10 * root.safeScale)
            y: Math.round(130 * root.safeScale)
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
            x: Math.round(106 * root.safeScale)
            y: Math.round(132 * root.safeScale)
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
                renderType: Text.CurveRendering
            }
        }
    }

    // =========================================================================
    // 5. PUFF (6th Style — Variable DynaPuff Bouncy Balloon, 4-Tone + GPU Outlines)
    // =========================================================================
    Item {
        id: puffView
        anchors.fill: parent
        visible: root.normalizedStyle === "puff"

        readonly property var puffAxes: root.customFontReady ? ({}) : ({ "wght": 700, "wdth": 100 })

        OutlinedBalloonDigit {
            x: Math.round(8 * root.safeScale)
            y: Math.round(0 * root.safeScale)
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
            x: Math.round(108 * root.safeScale)
            y: Math.round(-2 * root.safeScale)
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
            x: Math.round(12 * root.safeScale)
            y: Math.round(132 * root.safeScale)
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
            x: Math.round(108 * root.safeScale)
            y: Math.round(134 * root.safeScale)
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
                renderType: Text.CurveRendering
            }
        }
    }

    // =========================================================================
    // 6 & 7. GENUINE OPTICAL GLASS PIPELINE (macOS Tahoe Liquid + Sonoma Frosted)
    // Shared lazy Loader captures exact live wallpaper region behind the clock
    // with margin padding so refraction & wide blur never clamp at edges.
    // =========================================================================
    Loader {
        id: opticalGlassLoader
        anchors.fill: parent
        active: root.normalizedStyle === "liquid" || root.normalizedStyle === "frosted"
        visible: active
        sourceComponent: Item {
            id: glassStage
            anchors.fill: parent

            readonly property bool isLiquid: root.normalizedStyle === "liquid"
            readonly property string clockText: root.d0 + root.d1 + ":" + root.d2 + root.d3
            readonly property real padPx: Math.round(54 * root.safeScale)
            readonly property bool hasLiveBackdrop: root.backdropSourceItem !== null
                && root.backdropSourceItem.width > 4
                && root.backdropSourceItem.height > 4

            // Computed capture rect in backdropSourceItem coordinates + exact UV mapping
            property rect captureRect: Qt.rect(0, 0, Math.max(4, glassStage.width), Math.max(4, glassStage.height))
            property point bgOffset: Qt.point(0, 0)
            property point bgScale: Qt.point(1, 1)

            function syncBackdropMapping() {
                if (!glassStage.hasLiveBackdrop || glassStage.width <= 1 || glassStage.height <= 1) {
                    glassStage.captureRect = Qt.rect(0, 0, Math.max(4, glassStage.width), Math.max(4, glassStage.height));
                    glassStage.bgOffset = Qt.point(0, 0);
                    glassStage.bgScale = Qt.point(1, 1);
                    return;
                }
                const bg = root.backdropSourceItem;
                const bgW = bg.width;
                const bgH = bg.height;
                const p0 = glassStage.mapToItem(bg, 0, 0);
                const p1 = glassStage.mapToItem(bg, glassStage.width, glassStage.height);
                const x0 = Math.min(p0.x, p1.x);
                const y0 = Math.min(p0.y, p1.y);
                const x1 = Math.max(p0.x, p1.x);
                const y1 = Math.max(p0.y, p1.y);
                const pad = glassStage.padPx;

                const capX0 = Math.max(0, Math.min(bgW - 4, x0 - pad));
                const capY0 = Math.max(0, Math.min(bgH - 4, y0 - pad));
                const capX1 = Math.max(capX0 + 4, Math.min(bgW, x1 + pad));
                const capY1 = Math.max(capY0 + 4, Math.min(bgH, y1 + pad));
                const capW = Math.max(4, capX1 - capX0);
                const capH = Math.max(4, capY1 - capY0);

                glassStage.captureRect = Qt.rect(capX0, capY0, capW, capH);
                glassStage.bgOffset = Qt.point((x0 - capX0) / capW, (y0 - capY0) / capH);
                glassStage.bgScale = Qt.point(Math.max(1, x1 - x0) / capW, Math.max(1, y1 - y0) / capH);
            }

            Component.onCompleted: {
                syncBackdropMapping();
                Qt.callLater(syncBackdropMapping);
                settleSyncTimer.restart();
            }
            onWidthChanged: syncBackdropMapping()
            onHeightChanged: syncBackdropMapping()
            onVisibleChanged: {
                if (visible) {
                    syncBackdropMapping();
                    settleSyncTimer.restart();
                }
            }

            Connections {
                target: root
                function onXChanged() { glassStage.syncBackdropMapping(); }
                function onYChanged() { glassStage.syncBackdropMapping(); }
                function onWidthChanged() { glassStage.syncBackdropMapping(); }
                function onHeightChanged() { glassStage.syncBackdropMapping(); }
                function onBackdropSourceItemChanged() {
                    glassStage.syncBackdropMapping();
                    settleSyncTimer.restart();
                }
            }

            Connections {
                target: root.backdropSourceItem
                ignoreUnknownSignals: true
                function onWidthChanged() { glassStage.syncBackdropMapping(); }
                function onHeightChanged() { glassStage.syncBackdropMapping(); }
            }

            // Two quick settle ticks after Loader/Layout positioning finishes
            Timer {
                id: settleSyncTimer
                interval: 80
                repeat: false
                onTriggered: {
                    glassStage.syncBackdropMapping();
                    settleSyncTimer2.restart();
                }
            }
            Timer {
                id: settleSyncTimer2
                interval: 260
                repeat: false
                onTriggered: glassStage.syncBackdropMapping()
            }

            // Atmospheric alpine fallback backdrop if caller did not wire backdropSourceItem
            Item {
                id: fallbackBackdrop
                anchors.fill: parent
                visible: root.useGpuShaders && !glassStage.hasLiveBackdrop

                Rectangle {
                    anchors.fill: parent
                    gradient: Gradient {
                        orientation: Gradient.Vertical
                        GradientStop { position: 0.00; color: "#7AA4D6" }
                        GradientStop { position: 0.38; color: "#C5D8EC" }
                        GradientStop { position: 0.56; color: "#324968" }
                        GradientStop { position: 0.78; color: "#1E2E48" }
                        GradientStop { position: 1.00; color: "#4D6A8A" }
                    }
                }
                Rectangle {
                    x: parent.width * 0.12
                    y: parent.height * 0.16
                    width: parent.width * 0.42
                    height: parent.height * 0.34
                    radius: height * 0.5
                    color: Qt.rgba(0.95, 0.98, 1.0, 0.42)
                }
            }

            // 1. Live crisp wallpaper capture around clock (NEVER hides caller's wallpaper!)
            ShaderEffectSource {
                id: bgCrispTex
                width: Math.max(4, Math.round(glassStage.captureRect.width))
                height: Math.max(4, Math.round(glassStage.captureRect.height))
                visible: false
                sourceItem: glassStage.hasLiveBackdrop ? root.backdropSourceItem : fallbackBackdrop
                sourceRect: glassStage.hasLiveBackdrop
                    ? glassStage.captureRect
                    : Qt.rect(0, 0, fallbackBackdrop.width, fallbackBackdrop.height)
                hideSource: !glassStage.hasLiveBackdrop
                live: root.useGpuShaders
                smooth: true
                textureSize: Qt.size(
                    Math.max(4, Math.min(2048, Math.ceil(glassStage.captureRect.width * root.dpr))),
                    Math.max(4, Math.min(2048, Math.ceil(glassStage.captureRect.height * root.dpr)))
                )
            }

            // 2. Blurred live wallpaper pass:
            //    - Liquid Glass: moderate soft depth blur (blurMax: 22)
            //    - Frosted Glass: heavy creamy macOS Sonoma blur (blurMax: 64, blurMultiplier: 1.35)
            MultiEffect {
                id: bgBlurPass
                width: bgCrispTex.width
                height: bgCrispTex.height
                visible: root.useGpuShaders
                source: bgCrispTex
                blurEnabled: true
                blur: 1.0
                blurMax: glassStage.isLiquid ? 22 : 64
                blurMultiplier: glassStage.isLiquid ? 0.9 : 1.35
                autoPaddingEnabled: false
            }

            ShaderEffectSource {
                id: bgBlurredTex
                width: bgBlurPass.width
                height: bgBlurPass.height
                visible: false
                sourceItem: bgBlurPass
                hideSource: true
                live: root.useGpuShaders
                smooth: true
                textureSize: Qt.size(
                    Math.max(4, Math.min(1024, Math.ceil(bgBlurPass.width * (glassStage.isLiquid ? 0.75 : 0.5)))),
                    Math.max(4, Math.min(1024, Math.ceil(bgBlurPass.height * (glassStage.isLiquid ? 0.75 : 0.5))))
                )
            }

            // 3. Razor-sharp CurveRendering glyph source at full physical DPR
            Item {
                id: glassGlyphHolder
                anchors.fill: parent
                visible: root.useGpuShaders

                Text {
                    id: glassGlyphText
                    anchors.centerIn: parent
                    text: glassStage.clockText
                    color: "#FFFFFF"
                    font.family: root.flexFamily
                    font.pixelSize: Math.round((glassStage.isLiquid ? 166 : 162) * root.safeScale)
                    font.weight: glassStage.isLiquid ? Font.Bold : Font.DemiBold
                    font.letterSpacing: glassStage.isLiquid ? (2.0 * root.safeScale) : (-1.0 * root.safeScale)
                    font.variableAxes: root.customFontReady
                        ? ({})
                        : (glassStage.isLiquid
                            ? ({ "wght": 800, "ROND": 22, "wdth": 112 })
                            : ({ "wght": 680, "ROND": 28, "wdth": 106 }))
                    renderType: Text.CurveRendering
                    antialiasing: true
                }
            }

            readonly property size physCanvasSize: Qt.size(
                Math.max(4, Math.ceil(glassStage.width * root.dpr)),
                Math.max(4, Math.ceil(glassStage.height * root.dpr))
            )

            ShaderEffectSource {
                id: glassGlyphTex
                anchors.fill: parent
                visible: false
                sourceItem: glassGlyphHolder
                hideSource: true
                live: root.useGpuShaders
                smooth: true
                textureSize: glassStage.physCanvasSize
            }

            // 4. Smooth Gaussian bevel heightfield from crisp glyph alpha (gives C-infinity 3D glass normals)
            MultiEffect {
                id: glassBevelPass
                anchors.fill: parent
                visible: root.useGpuShaders
                source: glassGlyphTex
                blurEnabled: true
                blur: 1.0
                blurMax: Math.max(12, Math.min(48, Math.round((glassStage.isLiquid ? 30 : 20) * root.safeScale)))
                blurMultiplier: glassStage.isLiquid ? 0.92 : 0.78
                autoPaddingEnabled: false
            }

            ShaderEffectSource {
                id: glassBevelTex
                anchors.fill: parent
                visible: false
                sourceItem: glassBevelPass
                hideSource: true
                live: root.useGpuShaders
                smooth: true
                textureSize: glassStage.physCanvasSize
            }

            // 5A. Genuine macOS Tahoe Liquid Glass ShaderEffect
            ShaderEffect {
                anchors.fill: parent
                visible: root.useGpuShaders && glassStage.isLiquid
                smooth: true
                property variant glyphTex: glassGlyphTex
                property variant bevelTex: glassBevelTex
                property variant bgCrispTex: bgCrispTex
                property variant bgSoftTex: bgBlurredTex
                property size texSize: glassStage.physCanvasSize
                property point bgOffset: glassStage.bgOffset
                property point bgScale: glassStage.bgScale
                property real aodMode: root.aodMode ? 1.0 : 0.0
                property real pixelScale: root.safeScale * root.dpr
                fragmentShader: root.shaderDir + "liquid_glass.frag.qsb"
                z: 2
            }

            // 5B. Genuine macOS Sonoma/Sequoia Frosted Glass ShaderEffect
            ShaderEffect {
                anchors.fill: parent
                visible: root.useGpuShaders && !glassStage.isLiquid
                smooth: true
                property variant glyphTex: glassGlyphTex
                property variant bevelTex: glassBevelTex
                property variant bgBlurTex: bgBlurredTex
                property size texSize: glassStage.physCanvasSize
                property point bgOffset: glassStage.bgOffset
                property point bgScale: glassStage.bgScale
                property real aodMode: root.aodMode ? 1.0 : 0.0
                property real pixelScale: root.safeScale * root.dpr
                fragmentShader: root.shaderDir + "frosted_glass.frag.qsb"
                z: 2
            }

            // Software-renderer graceful fallback (no GPU RHI)
            Text {
                visible: !root.useGpuShaders
                anchors.centerIn: parent
                text: glassStage.clockText
                color: glassStage.isLiquid ? Qt.rgba(0.92, 0.96, 1.0, 0.78) : Qt.rgba(0.94, 0.97, 1.0, 0.88)
                font.family: root.flexFamily
                font.pixelSize: Math.round((glassStage.isLiquid ? 166 : 162) * root.safeScale)
                font.weight: glassStage.isLiquid ? Font.Bold : Font.DemiBold
                font.variableAxes: root.customFontReady
                    ? ({})
                    : (glassStage.isLiquid
                        ? ({ "wght": 800, "ROND": 22, "wdth": 112 })
                        : ({ "wght": 680, "ROND": 28, "wdth": 106 }))
                renderType: Text.CurveRendering
                antialiasing: true
                z: 2
            }

            Rectangle {
                visible: root.amPmText.length > 0
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.rightMargin: Math.round(10 * root.safeScale)
                anchors.bottomMargin: Math.round(10 * root.safeScale)
                radius: Math.round(10 * root.safeScale)
                color: glassStage.isLiquid ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.24)
                border.width: 1
                border.color: Qt.rgba(1, 1, 1, 0.48)
                implicitWidth: glassAmPm.implicitWidth + Math.round(14 * root.safeScale)
                implicitHeight: glassAmPm.implicitHeight + Math.round(6 * root.safeScale)
                z: 3

                Text {
                    id: glassAmPm
                    anchors.centerIn: parent
                    text: root.amPmText
                    color: "#FFFFFF"
                    font.family: root.flexFamily
                    font.pixelSize: Math.max(11, Math.round(16 * root.safeScale))
                    font.bold: true
                    renderType: Text.CurveRendering
                }
            }
        }
    }
}

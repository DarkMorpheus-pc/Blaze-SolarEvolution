// ==============================================================================
// Blaze AI Motion & Live Companion — Material You Wallpaper-Themed Edge Aurora
// Modeled on soft multi-lobe perimeter light bloom: erupts from the bottom edge,
// wraps all 4 edges + rounded corners in live Material You wallpaper colors,
// orbits gently, and dissolves smoothly to 0% idle GPU (`visible: false`).
// Always 100% click-through (never included in Wayland input mask: Region).
// ==============================================================================
import QtQuick

Item {
    id: auroraRoot

    property color primaryColor: "#80d4ff"
    property color secondaryColor: "#a78bfa"
    property color tertiaryColor: "#f472b6"
    property color containerColor: "#38bdf8"

    property real progress: 0.0
    property bool active: false

    signal finished()

    anchors.fill: parent
    visible: active
    enabled: false
    z: 5

    function trigger(p, s, t, c) {
        if (p) primaryColor = p
        if (s) secondaryColor = s
        if (t) tertiaryColor = t
        if (c) containerColor = c
        auroraAnim.stop()
        progress = 0.0
        active = true
        auroraCanvas.requestPaint()
        auroraAnim.start()
    }

    NumberAnimation {
        id: auroraAnim
        target: auroraRoot
        property: "progress"
        from: 0.0
        to: 1.0
        duration: 1650
        easing.type: Easing.Linear
        onFinished: {
            auroraRoot.active = false
            auroraRoot.progress = 0.0
            auroraRoot.finished()
        }
    }

    onProgressChanged: {
        if (active) {
            auroraCanvas.requestPaint()
        }
    }

    Canvas {
        id: auroraCanvas
        anchors.fill: parent
        renderTarget: Canvas.FramebufferObject
        renderStrategy: Canvas.Cooperative

        function rgbaStr(col, alpha) {
            var r = Math.round(col.r * 255)
            var g = Math.round(col.g * 255)
            var b = Math.round(col.b * 255)
            var a = Math.max(0.0, Math.min(1.0, alpha))
            return "rgba(" + r + "," + g + "," + b + "," + a.toFixed(4) + ")"
        }

        function smoothstep(edge0, edge1, x) {
            var t = Math.max(0.0, Math.min(1.0, (x - edge0) / (edge1 - edge0)))
            return t * t * (3.0 - 2.0 * t)
        }

        onPaint: {
            var ctx = getContext("2d")
            var w = width
            var h = height
            ctx.clearRect(0, 0, w, h)
            if (!auroraRoot.active || w <= 4 || h <= 4) {
                return
            }

            var t = auroraRoot.progress

            // Phase envelopes:
            // 1. Bottom eruption ramps immediately (0.0 -> 0.22), holds, dissolves (0.64 -> 1.0)
            var bottomIn = smoothstep(0.0, 0.20, t)
            var sideWrap = smoothstep(0.08, 0.36, t)
            var topWrap = smoothstep(0.18, 0.48, t)
            var fadeOut = 1.0 - smoothstep(0.64, 1.0, t)
            var master = fadeOut

            if (master <= 0.002) {
                return
            }

            // Responsive perimeter thickness scaled to screen size
            var minDim = Math.min(w, h)
            var bottomThick = Math.max(58, Math.min(130, minDim * 0.115)) * (0.72 + 0.28 * bottomIn)
            var sideThick = Math.max(32, Math.min(76, minDim * 0.062)) * (0.5 + 0.5 * sideWrap)
            var topThick = Math.max(28, Math.min(64, minDim * 0.052)) * (0.4 + 0.6 * topWrap)

            var c1 = auroraRoot.primaryColor
            var c2 = auroraRoot.secondaryColor
            var c3 = auroraRoot.tertiaryColor
            var c4 = auroraRoot.containerColor

            ctx.save()
            ctx.globalCompositeOperation = "source-over"

            // --- 1. Bottom feathered glow (broad Gemini-style bottom rise) ---
            var bAlpha = 0.72 * bottomIn * master
            var gradB = ctx.createLinearGradient(0, h, 0, h - bottomThick)
            gradB.addColorStop(0.0, rgbaStr(c1, bAlpha))
            gradB.addColorStop(0.32, rgbaStr(c2, bAlpha * 0.58))
            gradB.addColorStop(0.70, rgbaStr(c3, bAlpha * 0.18))
            gradB.addColorStop(1.0, rgbaStr(c3, 0.0))
            ctx.fillStyle = gradB
            ctx.fillRect(0, h - bottomThick, w, bottomThick)

            // --- 2. Left edge sweep ---
            if (sideWrap > 0.01) {
                var lAlpha = 0.58 * sideWrap * master
                var gradL = ctx.createLinearGradient(0, 0, sideThick, 0)
                gradL.addColorStop(0.0, rgbaStr(c2, lAlpha))
                gradL.addColorStop(0.38, rgbaStr(c1, lAlpha * 0.45))
                gradL.addColorStop(1.0, rgbaStr(c1, 0.0))
                ctx.fillStyle = gradL
                ctx.fillRect(0, 0, sideThick, h)

                // --- 3. Right edge sweep ---
                var gradR = ctx.createLinearGradient(w, 0, w - sideThick, 0)
                gradR.addColorStop(0.0, rgbaStr(c3, lAlpha))
                gradR.addColorStop(0.38, rgbaStr(c2, lAlpha * 0.45))
                gradR.addColorStop(1.0, rgbaStr(c2, 0.0))
                ctx.fillStyle = gradR
                ctx.fillRect(w - sideThick, 0, sideThick, h)
            }

            // --- 4. Top edge sweep ---
            if (topWrap > 0.01) {
                var tAlpha = 0.50 * topWrap * master
                var gradT = ctx.createLinearGradient(0, 0, 0, topThick)
                gradT.addColorStop(0.0, rgbaStr(c3, tAlpha))
                gradT.addColorStop(0.40, rgbaStr(c4, tAlpha * 0.42))
                gradT.addColorStop(1.0, rgbaStr(c4, 0.0))
                ctx.fillStyle = gradT
                ctx.fillRect(0, 0, w, topThick)
            }

            // --- 5. Orbiting Material You luminous lobes around the perimeter ---
            ctx.globalCompositeOperation = "lighter"
            var phase = t * Math.PI * 1.45

            var lobes = [
                {
                    cx: w * (0.50 + 0.24 * Math.sin(phase)),
                    cy: h + bottomThick * 0.15,
                    rad: Math.max(w * 0.36, bottomThick * 2.3),
                    col: c1,
                    a: 0.52 * bottomIn * master
                },
                {
                    cx: w * (0.24 + 0.16 * Math.cos(phase * 1.1)),
                    cy: h * (0.94 - 0.34 * sideWrap),
                    rad: Math.max(minDim * 0.26, sideThick * 2.6),
                    col: c2,
                    a: 0.42 * sideWrap * master
                },
                {
                    cx: w * (0.78 - 0.16 * Math.cos(phase * 0.95)),
                    cy: h * (0.92 - 0.38 * sideWrap),
                    rad: Math.max(minDim * 0.26, sideThick * 2.6),
                    col: c3,
                    a: 0.42 * sideWrap * master
                },
                {
                    cx: w * (0.50 - 0.26 * Math.sin(phase * 0.85)),
                    cy: -topThick * 0.12,
                    rad: Math.max(w * 0.30, topThick * 2.4),
                    col: c4,
                    a: 0.36 * topWrap * master
                }
            ]

            for (var i = 0; i < lobes.length; i++) {
                var lb = lobes[i]
                if (lb.a <= 0.005) continue
                var rg = ctx.createRadialGradient(lb.cx, lb.cy, 0, lb.cx, lb.cy, lb.rad)
                rg.addColorStop(0.0, rgbaStr(lb.col, lb.a))
                rg.addColorStop(0.42, rgbaStr(lb.col, lb.a * 0.38))
                rg.addColorStop(1.0, rgbaStr(lb.col, 0.0))
                ctx.fillStyle = rg
                ctx.fillRect(
                    Math.max(0, lb.cx - lb.rad),
                    Math.max(0, lb.cy - lb.rad),
                    Math.min(w, lb.rad * 2),
                    Math.min(h, lb.rad * 2)
                )
            }

            // --- 6. Crisp soft perimeter rim sheen hugging the rounded display frame ---
            var rimAlpha = 0.62 * sideWrap * master
            var rimGrad = ctx.createLinearGradient(0, h, w, 0)
            rimGrad.addColorStop(0.0, rgbaStr(c1, rimAlpha))
            rimGrad.addColorStop(0.35, rgbaStr(c2, rimAlpha))
            rimGrad.addColorStop(0.70, rgbaStr(c3, rimAlpha))
            rimGrad.addColorStop(1.0, rgbaStr(c1, rimAlpha))
            ctx.strokeStyle = rimGrad
            ctx.lineWidth = 4.5
            ctx.beginPath()
            var rr = 14
            var pad = 2.2
            ctx.moveTo(pad + rr, pad)
            ctx.lineTo(w - pad - rr, pad)
            ctx.quadraticCurveTo(w - pad, pad, w - pad, pad + rr)
            ctx.lineTo(w - pad, h - pad - rr)
            ctx.quadraticCurveTo(w - pad, h - pad, w - pad - rr, h - pad)
            ctx.lineTo(pad + rr, h - pad)
            ctx.quadraticCurveTo(pad, h - pad, pad, h - pad - rr)
            ctx.lineTo(pad, pad + rr)
            ctx.quadraticCurveTo(pad, pad, pad + rr, pad)
            ctx.closePath()
            ctx.stroke()

            ctx.restore()
        }
    }
}

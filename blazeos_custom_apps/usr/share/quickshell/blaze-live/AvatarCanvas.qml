// ==============================================================================
// Blaze Live Companion — Exact Vector Avatar Canvas
// Faithful QML Canvas port of `solarui/crates/solar-shell/src/companion_avatar.rs`:
// - All 8 shapes (circle, pebble, squircle, capsule, triangle, hexagon, cloud, droplet)
// - All 16 expressions + natural 4.2s blink pulse + Stolas round scholar glasses
// - Privacy & voice halo ring (amber Cloud / emerald Local / dashed slate paused)
// ==============================================================================
import QtQuick

Item {
    id: avatarRoot

    property string shape: "circle"
    property string expression: "neutral"
    property string bodyColor: "#1e1e22"
    property bool wearsGlasses: false
    property real gazeX: 0.0
    property real gazeY: 0.0
    property bool isBlinking: false
    property bool isCloud: true
    property bool sensitivePaused: false
    property string voiceState: "idle" // idle | listening | thinking | speaking
    property real voiceRms: 0.0
    property color auroraAccent: "#80d4ff"

    implicitWidth: 86
    implicitHeight: 86

    onShapeChanged: canvas.requestPaint()
    onExpressionChanged: canvas.requestPaint()
    onBodyColorChanged: canvas.requestPaint()
    onWearsGlassesChanged: canvas.requestPaint()
    onGazeXChanged: canvas.requestPaint()
    onGazeYChanged: canvas.requestPaint()
    onIsBlinkingChanged: canvas.requestPaint()
    onIsCloudChanged: canvas.requestPaint()
    onSensitivePausedChanged: canvas.requestPaint()
    onVoiceStateChanged: canvas.requestPaint()
    onVoiceRmsChanged: canvas.requestPaint()

    // Natural 4.2s blink cadence (120ms blink)
    Timer {
        interval: 4200
        running: true
        repeat: true
        onTriggered: {
            avatarRoot.isBlinking = true
            blinkOffTimer.restart()
        }
    }
    Timer {
        id: blinkOffTimer
        interval: 120
        repeat: false
        onTriggered: avatarRoot.isBlinking = false
    }

    // Subtle speaking/thinking breathing pulse ONLY when active (0% idle CPU!)
    property real pulsePhase: 0.0
    NumberAnimation on pulsePhase {
        running: avatarRoot.voiceState !== "idle"
        loops: Animation.Infinite
        from: 0.0
        to: Math.PI * 2.0
        duration: 1300
    }
    onPulsePhaseChanged: {
        if (voiceState !== "idle") canvas.requestPaint()
    }

    Canvas {
        id: canvas
        anchors.fill: parent
        antialiasing: true

        function parseHex(hexStr) {
            var clean = String(hexStr || "#1e1e22").trim().replace(/^#/, "")
            if (clean.length === 6) {
                var r = parseInt(clean.slice(0, 2), 16)
                var g = parseInt(clean.slice(2, 4), 16)
                var b = parseInt(clean.slice(4, 6), 16)
                if (!isNaN(r) && !isNaN(g) && !isNaN(b)) {
                    return { r: r / 255.0, g: g / 255.0, b: b / 255.0 }
                }
            }
            return { r: 0x1e / 255.0, g: 0x1e / 255.0, b: 0x22 / 255.0 }
        }

        function relLuminance(hexStr) {
            var c = parseHex(hexStr)
            return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
        }

        function buildRoundedPolygon(ctx, pts, cornerR) {
            var n = pts.length
            if (n < 3) return
            for (var i = 0; i < n; i++) {
                var prev = pts[(i + n - 1) % n]
                var curr = pts[i]
                var next = pts[(i + 1) % n]
                var vpx = prev[0] - curr[0], vpy = prev[1] - curr[1]
                var vnx = next[0] - curr[0], vny = next[1] - curr[1]
                var lp = Math.max(1e-6, Math.hypot(vpx, vpy))
                var ln = Math.max(1e-6, Math.hypot(vnx, vny))
                var trim = Math.min(cornerR, lp * 0.45, ln * 0.45)
                var sx = curr[0] + (vpx / lp) * trim
                var sy = curr[1] + (vpy / lp) * trim
                var ex = curr[0] + (vnx / ln) * trim
                var ey = curr[1] + (vny / ln) * trim
                if (i === 0) ctx.moveTo(sx, sy)
                else ctx.lineTo(sx, sy)
                var cp1x = sx + (2.0 / 3.0) * (curr[0] - sx)
                var cp1y = sy + (2.0 / 3.0) * (curr[1] - sy)
                var cp2x = ex + (2.0 / 3.0) * (curr[0] - ex)
                var cp2y = ey + (2.0 / 3.0) * (curr[1] - ey)
                ctx.bezierCurveTo(cp1x, cp1y, cp2x, cp2y, ex, ey)
            }
            ctx.closePath()
        }

        function traceBodyShape(ctx, shapeName, cx, cy, r) {
            ctx.beginPath()
            var tau = Math.PI * 2.0
            switch (String(shapeName || "circle").toLowerCase()) {
            case "pebble": {
                var p0x = cx - 0.08 * r, p0y = cy - 0.94 * r
                var p1x = cx + 0.96 * r, p1y = cy + 0.02 * r
                var p2x = cx + 0.02 * r, p2y = cy + 0.96 * r
                var p3x = cx - 0.96 * r, p3y = cy + 0.08 * r
                ctx.moveTo(p0x, p0y)
                ctx.bezierCurveTo(cx + 0.56 * r, cy - 0.96 * r, cx + 0.98 * r, cy - 0.52 * r, p1x, p1y)
                ctx.bezierCurveTo(cx + 0.94 * r, cy + 0.58 * r, cx + 0.54 * r, cy + 0.98 * r, p2x, p2y)
                ctx.bezierCurveTo(cx - 0.56 * r, cy + 0.94 * r, cx - 1.00 * r, cy + 0.60 * r, p3x, p3y)
                ctx.bezierCurveTo(cx - 0.92 * r, cy - 0.50 * r, cx - 0.62 * r, cy - 0.92 * r, p0x, p0y)
                ctx.closePath()
                break
            }
            case "squircle": {
                var a = r * 0.94
                var steps = 48
                var exp = 2.0 / 3.8
                for (var i = 0; i < steps; i++) {
                    var tt = (i / steps) * tau
                    var ct = Math.cos(tt), st = Math.sin(tt)
                    var sx = cx + a * Math.pow(Math.abs(ct), exp) * (ct >= 0 ? 1 : -1)
                    var sy = cy + a * Math.pow(Math.abs(st), exp) * (st >= 0 ? 1 : -1)
                    if (i === 0) ctx.moveTo(sx, sy)
                    else ctx.lineTo(sx, sy)
                }
                ctx.closePath()
                break
            }
            case "capsule": {
                var hw = r * 1.06, hh = r * 0.70, capDx = hw - hh
                ctx.arc(cx - capDx, cy, hh, Math.PI * 0.5, Math.PI * 1.5)
                ctx.arc(cx + capDx, cy, hh, -Math.PI * 0.5, Math.PI * 0.5)
                ctx.closePath()
                break
            }
            case "triangle": {
                buildRoundedPolygon(ctx, [
                    [cx, cy - r * 0.94],
                    [cx + r * 0.96, cy + r * 0.74],
                    [cx - r * 0.96, cy + r * 0.74]
                ], r * 0.30)
                break
            }
            case "hexagon": {
                var hpts = []
                for (var j = 0; j < 6; j++) {
                    var ang = j * (tau / 6.0)
                    hpts.push([cx + r * 1.02 * Math.cos(ang), cy + r * 0.96 * Math.sin(ang)])
                }
                buildRoundedPolygon(ctx, hpts, r * 0.22)
                break
            }
            case "cloud": {
                var bl = [cx - 0.56 * r, cy + 0.70 * r]
                var cl = [cx - 0.76 * r, cy - 0.14 * r]
                var tp = [cx + 0.02 * r, cy - 0.82 * r]
                var cr = [cx + 0.74 * r, cy - 0.08 * r]
                var br = [cx + 0.56 * r, cy + 0.70 * r]
                ctx.moveTo(bl[0], bl[1])
                ctx.bezierCurveTo(cx - 1.06 * r, cy + 0.68 * r, cx - 1.10 * r, cy + 0.04 * r, cl[0], cl[1])
                ctx.bezierCurveTo(cx - 0.66 * r, cy - 0.74 * r, cx - 0.28 * r, cy - 0.86 * r, tp[0], tp[1])
                ctx.bezierCurveTo(cx + 0.44 * r, cy - 0.80 * r, cx + 0.82 * r, cy - 0.44 * r, cr[0], cr[1])
                ctx.bezierCurveTo(cx + 1.10 * r, cy + 0.14 * r, cx + 1.02 * r, cy + 0.70 * r, br[0], br[1])
                ctx.bezierCurveTo(cx + 0.20 * r, cy + 0.74 * r, cx - 0.20 * r, cy + 0.74 * r, bl[0], bl[1])
                ctx.closePath()
                break
            }
            case "droplet": {
                var dtop = [cx, cy - 0.94 * r]
                var bcy = cy + 0.16 * r
                var brd = 0.78 * r
                ctx.moveTo(dtop[0], dtop[1])
                ctx.bezierCurveTo(cx + 0.18 * r, cy - 0.72 * r, cx + brd * 1.04, cy - 0.24 * r, cx + brd, bcy)
                ctx.arc(cx, bcy, brd, 0.0, Math.PI)
                ctx.bezierCurveTo(cx - brd * 1.04, cy - 0.24 * r, cx - 0.18 * r, cy - 0.72 * r, dtop[0], dtop[1])
                ctx.closePath()
                break
            }
            default: {
                ctx.arc(cx, cy, r, 0.0, tau)
                ctx.closePath()
                break
            }
            }
        }

        function fillPill(ctx, cx, cy, w, h, tilt) {
            ctx.save()
            ctx.translate(cx, cy)
            if (Math.abs(tilt) > 1e-6) ctx.rotate(tilt)
            var hw = Math.max(0.5, w * 0.5)
            var hh = Math.max(0.5, h * 0.5)
            var rad = Math.min(hw, hh)
            ctx.beginPath()
            ctx.arc(hw - rad, -hh + rad, rad, -Math.PI * 0.5, 0.0)
            ctx.arc(hw - rad, hh - rad, rad, 0.0, Math.PI * 0.5)
            ctx.arc(-hw + rad, hh - rad, rad, Math.PI * 0.5, Math.PI)
            ctx.arc(-hw + rad, -hh + rad, rad, Math.PI, Math.PI * 1.5)
            ctx.closePath()
            ctx.fill()
            ctx.restore()
        }

        function fillEllipse(ctx, cx, cy, rx, ry, tilt) {
            ctx.save()
            ctx.translate(cx, cy)
            if (Math.abs(tilt) > 1e-6) ctx.rotate(tilt)
            ctx.scale(Math.max(0.5, rx), Math.max(0.5, ry))
            ctx.beginPath()
            ctx.arc(0, 0, 1.0, 0, Math.PI * 2.0)
            ctx.fill()
            ctx.restore()
        }

        function fillSlantedLid(ctx, cx, cy, rx, ry, lidTilt, lidOffsetY) {
            ctx.save()
            ctx.translate(cx, cy)
            ctx.rotate(lidTilt)
            ctx.beginPath()
            ctx.rect(-rx * 2.0, lidOffsetY, rx * 4.0, ry * 3.0)
            ctx.clip()
            ctx.rotate(-lidTilt)
            ctx.scale(Math.max(0.5, rx), Math.max(0.5, ry))
            ctx.beginPath()
            ctx.arc(0, 0, 1.0, 0, Math.PI * 2.0)
            ctx.fill()
            ctx.restore()
        }

        function strokeSmileArc(ctx, cx, cy, w, archH, strokeW, tilt) {
            ctx.save()
            ctx.translate(cx, cy)
            if (Math.abs(tilt) > 1e-6) ctx.rotate(tilt)
            ctx.lineWidth = Math.max(1.2, strokeW)
            ctx.lineCap = "round"
            ctx.lineJoin = "round"
            ctx.beginPath()
            var hw = w * 0.5
            ctx.moveTo(-hw, archH * 0.35)
            ctx.bezierCurveTo(-hw * 0.45, -archH * 0.85, hw * 0.45, -archH * 0.85, hw, archH * 0.35)
            ctx.stroke()
            ctx.restore()
        }

        function drawEyes(ctx, expr, bodyHex, cx, cy, radius, gx, gy, blinking) {
            var eyeCol = relLuminance(bodyHex) > 0.65 ? "#141415" : "#f4f4f6"
            ctx.fillStyle = eyeCol
            ctx.strokeStyle = eyeCol

            var s = radius / 22.0
            var baseDx = 5.2 * s
            var exL = cx + gx - baseDx
            var exR = cx + gx + baseDx
            var ey = cy + gy - 1.4 * s

            if (blinking) {
                fillPill(ctx, exL, ey + 0.4 * s, 4.8 * s, Math.max(2.0, 2.2 * s), 0)
                fillPill(ctx, exR, ey + 0.4 * s, 4.8 * s, Math.max(2.0, 2.2 * s), 0)
                return
            }

            switch (String(expr || "neutral").toLowerCase()) {
            case "attentive":
                fillPill(ctx, exL, ey, 3.7 * s, 9.6 * s, 0)
                fillPill(ctx, exR, ey, 3.7 * s, 9.6 * s, 0)
                break
            case "surprised":
                fillEllipse(ctx, cx + gx - 5.6 * s, ey - 0.8 * s, 3.1 * s, 3.3 * s, 0)
                fillEllipse(ctx, cx + gx + 5.6 * s, ey - 0.8 * s, 3.1 * s, 3.3 * s, 0)
                break
            case "excited":
                fillEllipse(ctx, exL, ey - 0.5 * s, 2.3 * s, 5.2 * s, -0.04)
                fillEllipse(ctx, exR, ey - 0.5 * s, 2.3 * s, 5.2 * s, 0.04)
                break
            case "happy":
                strokeSmileArc(ctx, exL, ey, 5.0 * s, 3.2 * s, 2.1 * s, 0)
                strokeSmileArc(ctx, exR, ey, 5.0 * s, 3.2 * s, 2.1 * s, 0)
                break
            case "laughing":
                ctx.save()
                ctx.lineWidth = Math.max(1.3, 2.3 * s)
                ctx.lineCap = "round"
                ctx.lineJoin = "round"
                var xs = [exL, exR]
                for (var k = 0; k < 2; k++) {
                    ctx.beginPath()
                    ctx.moveTo(xs[k] - 2.6 * s, ey + 1.2 * s)
                    ctx.lineTo(xs[k], ey - 1.9 * s)
                    ctx.lineTo(xs[k] + 2.6 * s, ey + 1.2 * s)
                    ctx.stroke()
                }
                ctx.restore()
                break
            case "angry":
                fillSlantedLid(ctx, exL, ey + 0.4 * s, 2.4 * s, 4.4 * s, 0.34, -0.8 * s)
                fillSlantedLid(ctx, exR, ey + 0.4 * s, 2.4 * s, 4.4 * s, -0.34, -0.8 * s)
                break
            case "sad":
                fillSlantedLid(ctx, exL, ey + 0.8 * s, 2.4 * s, 4.0 * s, -0.32, -0.6 * s)
                fillSlantedLid(ctx, exR, ey + 0.8 * s, 2.4 * s, 4.0 * s, 0.32, -0.6 * s)
                break
            case "scared":
                fillEllipse(ctx, exL, ey - 0.6 * s, 1.7 * s, 4.2 * s, -0.14)
                fillEllipse(ctx, exR, ey - 0.6 * s, 1.7 * s, 4.2 * s, 0.14)
                break
            case "suspicious":
                fillPill(ctx, exL, ey + 0.4 * s, 4.8 * s, 2.2 * s, 0)
                fillSlantedLid(ctx, exR, ey + 0.2 * s, 2.4 * s, 3.2 * s, -0.06, -0.5 * s)
                break
            case "confused":
                fillPill(ctx, exL, ey + 1.1 * s, 3.3 * s, 5.4 * s, -0.08)
                fillEllipse(ctx, exR, ey - 1.1 * s, 2.1 * s, 4.3 * s, 0.04)
                break
            case "curious":
                fillEllipse(ctx, exL, ey + 0.3 * s, 1.8 * s, 3.3 * s, 0.04)
                fillEllipse(ctx, exR, ey - 0.7 * s, 2.4 * s, 4.8 * s, 0.08)
                break
            case "proud":
                strokeSmileArc(ctx, exL, ey - 0.2 * s, 5.0 * s, 2.3 * s, 2.1 * s, -0.08)
                strokeSmileArc(ctx, exR, ey - 0.2 * s, 5.0 * s, 2.3 * s, 2.1 * s, 0.08)
                break
            case "shy":
                fillPill(ctx, cx + gx - 4.3 * s, ey + 1.9 * s, 2.6 * s, 5.4 * s, 0.06)
                fillPill(ctx, cx + gx + 4.3 * s, ey + 1.9 * s, 2.6 * s, 5.4 * s, -0.06)
                break
            case "unimpressed":
                fillPill(ctx, exL, ey + 0.5 * s, 5.0 * s, 2.2 * s, 0)
                fillPill(ctx, exR, ey + 0.5 * s, 5.0 * s, 2.2 * s, 0)
                break
            case "sleepy":
                fillSlantedLid(ctx, exL, ey + 0.7 * s, 2.7 * s, 3.4 * s, 0.04, 0.0)
                fillSlantedLid(ctx, exR, ey + 0.7 * s, 2.7 * s, 3.4 * s, -0.04, 0.0)
                break
            default:
                fillPill(ctx, exL, ey, 3.3 * s, 8.2 * s, 0)
                fillPill(ctx, exR, ey, 3.3 * s, 8.2 * s, 0)
                break
            }
        }

        function drawGlasses(ctx, bodyHex, cx, cy, radius, gx, gy, drawRims) {
            var s = radius / 22.0
            var ox = gx * 0.48, oy = gy * 0.48
            var lensDx = 5.55 * s, lensR = 4.65 * s
            var ly = cy + oy - 1.3 * s
            var lx = cx + ox - lensDx, rx = cx + ox + lensDx
            var lightBody = relLuminance(bodyHex) > 0.65

            if (!drawRims) {
                ctx.save()
                ctx.fillStyle = lightBody ? "rgba(20,23,36,0.08)" : "rgba(245,247,255,0.09)"
                ctx.beginPath(); ctx.arc(lx, ly, lensR, 0, Math.PI * 2); ctx.fill()
                ctx.beginPath(); ctx.arc(rx, ly, lensR, 0, Math.PI * 2); ctx.fill()
                ctx.restore()
                return
            }

            ctx.save()
            ctx.strokeStyle = lightBody ? "rgba(255,255,255,0.42)" : "rgba(255,255,255,0.24)"
            ctx.lineWidth = Math.max(0.8, 0.95 * s)
            ctx.lineCap = "round"
            var cxs = [lx, rx]
            for (var m = 0; m < 2; m++) {
                ctx.beginPath()
                ctx.moveTo(cxs[m] - 2.3 * s, ly - 1.2 * s)
                ctx.lineTo(cxs[m] - 0.9 * s, ly - 2.6 * s)
                ctx.stroke()
            }

            ctx.strokeStyle = lightBody ? "rgba(36,36,43,0.94)" : "rgba(245,217,143,0.95)"
            ctx.lineWidth = Math.max(1.05, 1.42 * s)
            ctx.lineCap = "round"
            ctx.lineJoin = "round"
            ctx.beginPath(); ctx.arc(lx, ly, lensR, 0, Math.PI * 2); ctx.stroke()
            ctx.beginPath(); ctx.arc(rx, ly, lensR, 0, Math.PI * 2); ctx.stroke()

            ctx.beginPath()
            ctx.moveTo(lx + lensR * 0.96, ly - 0.55 * s)
            ctx.bezierCurveTo(cx + ox - 0.45 * s, ly - 1.55 * s, cx + ox + 0.45 * s, ly - 1.55 * s, rx - lensR * 0.96, ly - 0.55 * s)
            ctx.stroke()

            ctx.beginPath()
            ctx.moveTo(lx - lensR, ly - 0.35 * s)
            ctx.lineTo(lx - lensR - 2.4 * s, ly - 0.95 * s)
            ctx.stroke()

            ctx.beginPath()
            ctx.moveTo(rx + lensR, ly - 0.35 * s)
            ctx.lineTo(rx + lensR + 2.4 * s, ly - 0.95 * s)
            ctx.stroke()
            ctx.restore()
        }

        onPaint: {
            var ctx = getContext("2d")
            ctx.clearRect(0, 0, width, height)
            var cx = width * 0.5
            var cy = height * 0.5
            var bodyR = Math.min(width, height) * 0.36

            // 1. Voice / Privacy outer status halo ring
            var voiceBoost = (avatarRoot.voiceState === "listening" || avatarRoot.voiceState === "speaking")
                ? (0.5 + 0.5 * Math.sin(avatarRoot.pulsePhase) + Math.min(0.6, avatarRoot.voiceRms * 2.2))
                : (avatarRoot.voiceState === "thinking" ? 0.35 + 0.25 * Math.sin(avatarRoot.pulsePhase) : 0.0)

            var haloColor = avatarRoot.sensitivePaused
                ? "rgba(148,163,184,0.65)"
                : (avatarRoot.isCloud ? "rgba(251,191,36,0.72)" : "rgba(52,211,153,0.78)")

            if (voiceBoost > 0.01) {
                var glowR = bodyR + 8 + voiceBoost * 6
                var rg = ctx.createRadialGradient(cx, cy, bodyR * 0.8, cx, cy, glowR)
                rg.addColorStop(0.0, haloColor)
                rg.addColorStop(1.0, "rgba(0,0,0,0)")
                ctx.fillStyle = rg
                ctx.beginPath()
                ctx.arc(cx, cy, glowR, 0, Math.PI * 2)
                ctx.fill()
            }

            ctx.save()
            ctx.strokeStyle = haloColor
            ctx.lineWidth = 2.0
            if (avatarRoot.sensitivePaused && ctx.setLineDash) {
                ctx.setLineDash([4, 4])
            }
            ctx.beginPath()
            ctx.arc(cx, cy, bodyR + 4.5, 0, Math.PI * 2)
            ctx.stroke()
            ctx.restore()

            // 2. Soft grounding shadow underneath floating character
            var shGrad = ctx.createRadialGradient(cx, cy + bodyR * 0.88, 2, cx, cy + bodyR * 0.88, bodyR * 0.92)
            shGrad.addColorStop(0.0, "rgba(0,0,0,0.42)")
            shGrad.addColorStop(1.0, "rgba(0,0,0,0.0)")
            ctx.fillStyle = shGrad
            ctx.fillRect(cx - bodyR, cy + bodyR * 0.5, bodyR * 2, bodyR * 0.8)

            // 3. Companion body fill + subtle hairline border
            traceBodyShape(ctx, avatarRoot.shape, cx, cy, bodyR)
            ctx.fillStyle = avatarRoot.bodyColor
            ctx.fill()
            ctx.strokeStyle = relLuminance(avatarRoot.bodyColor) > 0.65
                ? "rgba(20,20,23,0.24)"
                : "rgba(237,237,242,0.20)"
            ctx.lineWidth = 1.2
            ctx.stroke()

            // 4. Eyes + optional round spectacles (Stolas)
            if (avatarRoot.wearsGlasses) {
                drawGlasses(ctx, avatarRoot.bodyColor, cx, cy, bodyR, avatarRoot.gazeX, avatarRoot.gazeY, false)
                drawEyes(ctx, avatarRoot.expression, avatarRoot.bodyColor, cx, cy, bodyR * 0.84, avatarRoot.gazeX, avatarRoot.gazeY, avatarRoot.isBlinking)
                drawGlasses(ctx, avatarRoot.bodyColor, cx, cy, bodyR, avatarRoot.gazeX, avatarRoot.gazeY, true)
            } else {
                drawEyes(ctx, avatarRoot.expression, avatarRoot.bodyColor, cx, cy, bodyR, avatarRoot.gazeX, avatarRoot.gazeY, avatarRoot.isBlinking)
            }
        }
    }
}

.pragma library

// Curated Living Expressive (Material 3 Expressive) Celestial Primitives
// & Blaze Kinetic 5x7 Circular Dot-Matrix Glyph Renderer.

function drawScallopedPolar(ctx, cx, cy, baseR, amp, lobes, rot, steps) {
    ctx.beginPath()
    for (var i = 0; i <= steps; i++) {
        var theta = (i / steps) * Math.PI * 2.0
        var r = baseR + amp * Math.cos(lobes * theta)
        var x = cx + r * Math.cos(theta + rot)
        var y = cy + r * Math.sin(theta + rot)
        if (i === 0) ctx.moveTo(x, y)
        else ctx.lineTo(x, y)
    }
    ctx.closePath()
}

// 1. Soft Burst (10-lobe luminous star burst)
function drawSoftBurst(ctx, cx, cy, radius, rot) {
    drawScallopedPolar(ctx, cx, cy, radius * 0.78, radius * 0.24, 10, rot, 96)
    ctx.fill()
}

// 2. Sunny (8-lobe soft rounded sun star)
function drawSunny(ctx, cx, cy, radius, rot) {
    drawScallopedPolar(ctx, cx, cy, radius * 0.80, radius * 0.20, 8, rot, 84)
    ctx.fill()
}

// 3. 4-Leaf Clover (4-lobed organic celestial clover)
function drawFourLeafClover(ctx, cx, cy, radius, rot) {
    ctx.save()
    ctx.translate(cx, cy)
    ctx.rotate(rot)
    var lobeOffset = radius * 0.36
    var lobeR = radius * 0.48
    var dirs = [
        [lobeOffset, 0],
        [-lobeOffset, 0],
        [0, lobeOffset],
        [0, -lobeOffset]
    ]
    ctx.beginPath()
    for (var i = 0; i < dirs.length; i++) {
        var dx = dirs[i][0]
        var dy = dirs[i][1]
        ctx.moveTo(dx + lobeR, dy)
        ctx.arc(dx, dy, lobeR, 0, Math.PI * 2.0, false)
    }
    ctx.fill()
    ctx.restore()
}

// 4. Puffy Diamond (4-bulge soft organic diamond star)
function drawPuffyDiamond(ctx, cx, cy, radius, rot) {
    drawScallopedPolar(ctx, cx, cy, radius * 0.72, radius * 0.28, 4, rot, 72)
    ctx.fill()
}

// 5. Diamond (soft-cornered vertical celestial diamond)
function drawDiamond(ctx, cx, cy, radius, rot) {
    ctx.save()
    ctx.translate(cx, cy)
    ctx.rotate(rot)
    var rx = radius * 0.68
    var ry = radius * 1.05
    var c = radius * 0.16
    ctx.beginPath()
    ctx.moveTo(0, -ry)
    ctx.quadraticCurveTo(c, -c, rx, 0)
    ctx.quadraticCurveTo(c, c, 0, ry)
    ctx.quadraticCurveTo(-c, c, -rx, 0)
    ctx.quadraticCurveTo(-c, -c, 0, -ry)
    ctx.closePath()
    ctx.fill()
    ctx.restore()
}

function drawCuratedStar(ctx, shapeIdx, cx, cy, radius, rot) {
    switch (shapeIdx % 5) {
    case 0:
        drawSoftBurst(ctx, cx, cy, radius, rot)
        break
    case 1:
        drawSunny(ctx, cx, cy, radius, rot)
        break
    case 2:
        drawFourLeafClover(ctx, cx, cy, radius, rot)
        break
    case 3:
        drawPuffyDiamond(ctx, cx, cy, radius, rot)
        break
    default:
        drawDiamond(ctx, cx, cy, radius, rot)
        break
    }
}

// Blaze Kinetic 5x7 Circular Dot-Matrix Font (digits + core uppercase)
var GLYPHS_5X7 = {
    "0": [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    "1": [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "2": [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
    "3": [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
    "4": [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    "5": [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    "6": [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    "7": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    "8": [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    "9": [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
    "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "B": [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
    "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    "L": [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    "Z": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
    " ": [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
}

function drawDotMatrixText(ctx, text, centerX, centerY, pitch, dotRadius, inkColor, emberColor) {
    drawDotMatrixTextAnimated(ctx, text, centerX, centerY, pitch, dotRadius, inkColor, emberColor, 1.0)
}

function drawDotMatrixTextAnimated(ctx, text, centerX, centerY, pitch, dotRadius, inkColor, emberColor, progress) {
    var p = Math.max(0.0, Math.min(1.0, progress))
    if (p <= 0.0) return
    var str = String(text || "").toUpperCase()
    var charAdvance = 6 // 5 cols + 1 col spacing
    var totalCols = str.length * charAdvance - 1
    if (emberColor) totalCols += 2
    var totalW = totalCols * pitch
    var totalH = 7 * pitch
    var startX = centerX - totalW * 0.5
    var startY = centerY - totalH * 0.5

    // White dot-matrix characters ignite progressively left-to-right with organic starlight stagger (0.0 -> 0.84)
    for (var i = 0; i < str.length; i++) {
        var rows = GLYPHS_5X7[str.charAt(i)] || GLYPHS_5X7[" "]
        var ox = startX + i * charAdvance * pitch
        for (var r = 0; r < 7; r++) {
            var bits = rows[r]
            for (var c = 0; c < 5; c++) {
                if ((bits & (1 << (4 - c))) !== 0) {
                    var colFrac = (i * charAdvance + c) / Math.max(1, totalCols)
                    var jitter = Math.abs(Math.sin((i * 31 + r * 17 + c * 13) * 1.618)) * 0.22
                    var threshold = colFrac * 0.58 + jitter
                    var dotAlpha = Math.max(0.0, Math.min(1.0, (p - threshold) / 0.16))
                    if (dotAlpha <= 0.0) continue
                    var px = ox + c * pitch + pitch * 0.5
                    var py = startY + r * pitch + pitch * 0.5
                    var rad = dotRadius * (0.45 + 0.55 * dotAlpha)
                    ctx.save()
                    ctx.globalAlpha = dotAlpha
                    ctx.fillStyle = inkColor
                    ctx.beginPath()
                    ctx.arc(px, py, rad, 0, Math.PI * 2.0, false)
                    ctx.fill()
                    ctx.restore()
                }
            }
        }
    }

    // Trailing Blaze Ember Red dot ignites last (0.82 -> 1.0) with a gentle pulse glow
    if (emberColor && p > 0.80) {
        var ep = Math.max(0.0, Math.min(1.0, (p - 0.80) / 0.20))
        var pulse = ep < 0.65 ? (1.0 + 0.45 * Math.sin((ep / 0.65) * Math.PI)) : 1.0
        var ex = startX + (totalCols - 0.5) * pitch
        var ey = startY + 6.5 * pitch
        ctx.save()
        if (pulse > 1.02) {
            ctx.globalAlpha = 0.28 * ep
            ctx.fillStyle = emberColor
            ctx.beginPath()
            ctx.arc(ex, ey, dotRadius * 2.4 * pulse, 0, Math.PI * 2.0, false)
            ctx.fill()
        }
        ctx.globalAlpha = ep
        ctx.fillStyle = emberColor
        ctx.beginPath()
        ctx.arc(ex, ey, dotRadius * 1.18 * (0.7 + 0.3 * pulse), 0, Math.PI * 2.0, false)
        ctx.fill()
        ctx.restore()
    }
}

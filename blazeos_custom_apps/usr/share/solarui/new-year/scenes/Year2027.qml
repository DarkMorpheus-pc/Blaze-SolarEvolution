import QtQuick
import QtQuick.Effects
import "../ExpressiveShapes.js" as Shapes

// BlazeOS Annual New Year Tradition — Chapter 2027: "A New Universe Begins."
// Fuses Living Expressive (curated 5-shape pastel celestial starfield + Google Sans Flex
// wide-kinetic variable punchline) with Blaze Kinetic (pure-white circular dot-matrix
// fireworks + Blaze Ember #E02626 core spark + Noto Serif editorial lines + 5x7 dot mark).
Item {
    id: scene

    property bool reducedMotion: false
    property int yearNumber: 2027
    property string chapterTitle: "A New Universe Begins."
    property bool isPrimaryMonitor: true
    property double syncStartEpochMs: 0

    signal finished()
    signal frameSampled(double nowMs)

    property real elapsedSec: 0.0
    property bool initialized: false
    property var dustStars: []
    property var expressiveStars: []
    property var rockets: []
    property var particles: []
    property var launchSchedule: []
    property double lastTickMs: 0
    property double localStartMs: 0

    // Audio-synced timeline (trimmed from 02:15 -> 38.5s clip, then holds serenely forever
    // until the user clicks "Yeni bir yıla adım at" or presses Esc).
    readonly property real climaxSec: 7.0

    // Deterministic pseudo-random helper so every monitor in --all-monitors stays coherent
    function hashRand(seed) {
        var x = Math.sin(seed * 12.9898 + 78.233) * 43758.5453
        return x - Math.floor(x)
    }

    function initUniverse() {
        if (width <= 0 || height <= 0) return
        var dustCount = reducedMotion ? 26 : 68
        var shapeCount = reducedMotion ? 7 : 15
        var palettes = ["#D0BCFF", "#F2B8B5", "#E8DEF8", "#C8E6FF", "#FFF3D6"]

        var d = []
        for (var i = 0; i < dustCount; i++) {
            d.push({
                x: hashRand(i * 3.1 + 1.0) * width,
                y: hashRand(i * 3.1 + 2.0) * height * 0.82,
                r: 0.7 + hashRand(i * 3.1 + 3.0) * 1.35,
                phase: hashRand(i * 3.1 + 4.0) * Math.PI * 2.0,
                speed: 0.6 + hashRand(i * 3.1 + 5.0) * 1.4
            })
        }
        dustStars = d

        // Curated 5-shape Living Expressive subset:
        // 0: Soft burst, 1: Sunny, 2: 4-leaf clover, 3: Puffy diamond, 4: Diamond
        var s = []
        for (var j = 0; j < shapeCount; j++) {
            var lane = (j + 0.5) / shapeCount
            var jitterX = (hashRand(j * 7.3 + 11.0) - 0.5) * (width / shapeCount) * 0.7
            var sx = Math.max(48, Math.min(width - 48, lane * width + jitterX))
            var sy = height * (0.08 + hashRand(j * 7.3 + 13.0) * 0.50)
            // Keep center reading band slightly calmer
            if (sy > height * 0.36 && sy < height * 0.56 && sx > width * 0.25 && sx < width * 0.75) {
                sy = height * (0.10 + hashRand(j * 7.3 + 19.0) * 0.20)
            }
            s.push({
                shapeIdx: j % 5,
                x: sx,
                y: sy,
                radius: 5.5 + hashRand(j * 7.3 + 17.0) * 6.5,
                rot: hashRand(j * 7.3 + 23.0) * Math.PI * 2.0,
                rotSpeed: (hashRand(j * 7.3 + 29.0) - 0.5) * (reducedMotion ? 0.08 : 0.24),
                phase: hashRand(j * 7.3 + 31.0) * Math.PI * 2.0,
                twinkleSpeed: 0.7 + hashRand(j * 7.3 + 37.0) * 0.9,
                color: palettes[j % palettes.length]
            })
        }
        expressiveStars = s

        // Choreographed Blaze Kinetic white dot-matrix fireworks locked to 02:15+ audio peaks:
        // 1.5s peak (0.951), 5.5s surge (0.871), 7.0s GRAND CLIMAX (0.854),
        // 14.1s piano resonance (0.458), 28.5s final warm chord (0.460)
        launchSchedule = [
            { t: 0.20, xFrac: 0.30, targetYFrac: 0.26, launched: false, scale: 1.02 },
            { t: 4.15, xFrac: 0.72, targetYFrac: 0.24, launched: false, scale: 0.96 },
            { t: 5.65, xFrac: 0.38, targetYFrac: 0.21, launched: false, scale: 1.18 },
            { t: 5.72, xFrac: 0.62, targetYFrac: 0.23, launched: false, scale: 1.14 },
            { t: 12.75, xFrac: 0.24, targetYFrac: 0.28, launched: false, scale: 0.88 },
            { t: 27.15, xFrac: 0.68, targetYFrac: 0.22, launched: false, scale: 1.06 }
        ]
        rockets = []
        particles = []
        initialized = true
    }

    function spawnRocket(xFrac, targetYFrac, scale) {
        var sx = width * xFrac
        var sy = height + 10
        var ty = height * targetYFrac
        var travelDist = sy - ty
        var speed = travelDist / 1.35
        rockets.push({
            x: sx,
            y: sy,
            vx: (xFrac < 0.5 ? 14 : -14),
            vy: -speed,
            targetY: ty,
            scale: scale,
            trail: []
        })
    }

    function explodeRocket(r) {
        // Inner core: brief Blaze Ember Red (#E02626) spark accents
        var emberCount = reducedMotion ? 4 : 8
        for (var e = 0; e < emberCount; e++) {
            var ea = (e / emberCount) * Math.PI * 2.0
            var es = (34 + (e % 2) * 18) * r.scale
            particles.push({
                x: r.x,
                y: r.y,
                vx: Math.cos(ea) * es,
                vy: Math.sin(ea) * es,
                radius: 2.3,
                life: 0.0,
                maxLife: 0.75,
                ember: true
            })
        }

        // Outer & mid concentric Blaze Kinetic pure-white circular dot rings
        var outerCount = reducedMotion ? 16 : 32
        for (var i = 0; i < outerCount; i++) {
            var ang = (i / outerCount) * Math.PI * 2.0
            var spd = (118 + (i % 3) * 14) * r.scale
            particles.push({
                x: r.x,
                y: r.y,
                vx: Math.cos(ang) * spd,
                vy: Math.sin(ang) * spd,
                radius: 2.6,
                life: 0.0,
                maxLife: 2.35 + (i % 4) * 0.14,
                ember: false
            })
        }

        var midCount = reducedMotion ? 10 : 18
        for (var m = 0; m < midCount; m++) {
            var mang = ((m + 0.5) / midCount) * Math.PI * 2.0
            var mspd = (68 + (m % 2) * 12) * r.scale
            particles.push({
                x: r.x,
                y: r.y,
                vx: Math.cos(mang) * mspd,
                vy: Math.sin(mang) * mspd,
                radius: 2.0,
                life: 0.0,
                maxLife: 1.9 + (m % 3) * 0.15,
                ember: false
            })
        }
    }

    function stepSimulation(dt, nowMs) {
        if (!initialized) initUniverse()
        if (!initialized) return

        if (syncStartEpochMs > 0) {
            var synced = (nowMs - syncStartEpochMs) / 1000.0
            if (synced >= 0.0 && synced < 86400.0) {
                elapsedSec = synced
            } else {
                elapsedSec += dt
            }
        } else {
            if (localStartMs <= 0) localStartMs = nowMs
            elapsedSec = Math.max(0.0, (nowMs - localStartMs) / 1000.0)
        }

        for (var s = 0; s < launchSchedule.length; s++) {
            var item = launchSchedule[s]
            if (!item.launched && elapsedSec >= item.t) {
                item.launched = true
                spawnRocket(item.xFrac, item.targetYFrac, item.scale)
            }
        }

        // Update rising rockets
        var nextRockets = []
        for (var i = 0; i < rockets.length; i++) {
            var rk = rockets[i]
            rk.trail.push({ x: rk.x, y: rk.y, age: 0.0 })
            if (rk.trail.length > (reducedMotion ? 10 : 20)) rk.trail.shift()
            for (var tr = 0; tr < rk.trail.length; tr++) {
                rk.trail[tr].age += dt
            }
            rk.x += rk.vx * dt
            rk.y += rk.vy * dt
            rk.vy *= Math.pow(0.92, dt * 60.0 * 0.08)
            if (rk.y <= rk.targetY) {
                explodeRocket(rk)
            } else {
                nextRockets.push(rk)
            }
        }
        rockets = nextRockets

        // Update burst dot particles
        var nextParticles = []
        for (var p = 0; p < particles.length; p++) {
            var pt = particles[p]
            pt.life += dt
            if (pt.life >= pt.maxLife) continue
            var drag = Math.pow(0.965, dt * 60.0)
            pt.vx *= drag
            pt.vy = pt.vy * drag + 26.0 * dt
            pt.x += pt.vx * dt
            pt.y += pt.vy * dt
            nextParticles.push(pt)
        }
        particles = nextParticles
    }

    function easeOutQuint(u) {
        var c = Math.max(0.0, Math.min(1.0, u))
        return 1.0 - Math.pow(1.0 - c, 5.0)
    }

    // Smooth opacity envelope for timed poetic lines (pass fadeOutStart < 0 to stay visible forever)
    function beatOpacity(t, start, fadeInEnd, fadeOutStart, end) {
        if (t < start) return 0.0
        if (t < fadeInEnd) return easeOutQuint((t - start) / Math.max(0.01, fadeInEnd - start))
        if (fadeOutStart >= 0 && end > fadeOutStart) {
            if (t > end) return 0.0
            if (t > fadeOutStart) {
                var outU = (end - t) / Math.max(0.01, end - fadeOutStart)
                return outU * outU
            }
        }
        return 1.0
    }

    function beatBlur(t, start, fadeInEnd, fadeOutStart, end) {
        if (reducedMotion) return 0.0
        if (t < start) return 0.32
        if (t < fadeInEnd) {
            var u = easeOutQuint((t - start) / Math.max(0.01, fadeInEnd - start))
            return 0.32 * (1.0 - u)
        }
        if (fadeOutStart >= 0 && end > fadeOutStart) {
            if (t > end) return 0.26
            if (t > fadeOutStart) {
                var outU = (t - fadeOutStart) / Math.max(0.01, end - fadeOutStart)
                return 0.26 * outU * outU
            }
        }
        return 0.0
    }

    function beatFloatY(t, start, fadeInEnd) {
        if (t <= start) return 14.0
        if (t >= fadeInEnd) return 0.0
        return 14.0 * (1.0 - easeOutQuint((t - start) / Math.max(0.01, fadeInEnd - start)))
    }

    function morphProgress(t, start, duration) {
        if (t <= start) return 0.0
        if (t >= start + duration) return 1.0
        return easeOutQuint((t - start) / Math.max(0.01, duration))
    }

    // Reusable organic word-by-word wave + focus-pull poetic sentence component
    component PoeticSentence: Item {
        id: ps
        property var words: []
        property real startSec: 0.0
        property real fadeOutStartSec: 5.0
        property real endSec: 6.5
        property real pixelSize: 40
        property real staggerSec: 0.115
        property real wordFadeSec: 0.85

        readonly property real exitOpacity: {
            var t = scene.elapsedSec
            if (t < startSec) return 0.0
            if (fadeOutStartSec >= 0 && endSec > fadeOutStartSec) {
                if (t > endSec) return 0.0
                if (t > fadeOutStartSec) {
                    var u = (endSec - t) / Math.max(0.01, endSec - fadeOutStartSec)
                    return u * u
                }
            }
            return 1.0
        }
        readonly property real sentenceBlur: scene.beatBlur(
            scene.elapsedSec,
            startSec,
            startSec + Math.max(1.0, words.length * staggerSec + 0.55),
            fadeOutStartSec,
            endSec
        )

        implicitHeight: wordRow.implicitHeight
        visible: exitOpacity > 0.001

        Item {
            id: wordContainer
            anchors.centerIn: parent
            width: Math.min(ps.width, wordRow.implicitWidth + 32)
            height: wordRow.implicitHeight + 24
            layer.enabled: !scene.reducedMotion && ps.sentenceBlur > 0.01
            layer.effect: MultiEffect {
                blurEnabled: true
                blur: ps.sentenceBlur
                blurMax: 24
            }

            Row {
                id: wordRow
                anchors.centerIn: parent
                spacing: Math.round(ps.pixelSize * 0.28)
                Repeater {
                    model: ps.words
                    Text {
                        required property string modelData
                        required property int index
                        readonly property real wStart: ps.startSec + index * ps.staggerSec
                        readonly property real wProgress: scene.morphProgress(scene.elapsedSec, wStart, ps.wordFadeSec)
                        text: modelData
                        color: "#F5F5F5"
                        opacity: wProgress * ps.exitOpacity
                        transform: Translate {
                            y: (1.0 - wProgress) * 11.0
                        }
                        font.family: "Noto Serif"
                        font.pixelSize: ps.pixelSize
                        font.weight: Font.Light
                        font.letterSpacing: 0.8 + (1.0 - wProgress) * 1.4
                    }
                }
            }
        }
    }

    onWidthChanged: if (width > 0 && height > 0 && !initialized) initUniverse()
    onHeightChanged: if (width > 0 && height > 0 && !initialized) initUniverse()
    onReducedMotionChanged: if (initialized) initUniverse()
    onYearNumberChanged: if (dotYearCanvas) dotYearCanvas.requestPaint()

    Timer {
        id: frameTimer
        interval: {
            var calmHold = scene.elapsedSec >= 32.0 && scene.rockets.length === 0 && scene.particles.length === 0
            if (scene.reducedMotion) {
                return calmHold ? 500 : 100
            }
            return calmHold ? 50 : 16
        }
        running: true
        repeat: true
        onTriggered: {
            var now = Date.now()
            if (scene.isPrimaryMonitor) {
                scene.frameSampled(now)
            }
            var maxDt = scene.reducedMotion ? 0.16 : 0.05
            var dt = scene.lastTickMs > 0 ? Math.min(maxDt, (now - scene.lastTickMs) / 1000.0) : (scene.reducedMotion ? 0.10 : 0.016)
            scene.lastTickMs = now
            scene.stepSimulation(dt, now)
            skyCanvas.requestPaint()
            if (scene.elapsedSec >= 26.2 && scene.elapsedSec <= 29.0) {
                dotYearCanvas.requestPaint()
            }
        }
    }

    // Fullscreen Cosmic Sky + Living Expressive Stars + Blaze Kinetic Fireworks Canvas
    Canvas {
        id: skyCanvas
        anchors.fill: parent
        renderStrategy: Canvas.Threaded

        onPaint: {
            var ctx = getContext("2d")
            var w = width
            var h = height
            if (w <= 0 || h <= 0) return

            ctx.clearRect(0, 0, w, h)

            // 1. Deep Cosmic Obsidian Backdrop (100% opaque — shell.qml masterOpacity handles fade)
            // In reducedMotion (software GL / VM), use a flat obsidian fill to avoid 3x fullscreen
            // per-pixel software radial/linear gradient rasterizations every tick.
            if (scene.reducedMotion) {
                ctx.fillStyle = "#080710"
                ctx.fillRect(0, 0, w, h)
            } else {
                var skyGrad = ctx.createLinearGradient(0, 0, 0, h)
                skyGrad.addColorStop(0.0, "rgba(5, 5, 8, 1.0)")
                skyGrad.addColorStop(0.62, "rgba(9, 8, 16, 1.0)")
                skyGrad.addColorStop(1.0, "rgba(15, 11, 22, 1.0)")
                ctx.fillStyle = skyGrad
                ctx.fillRect(0, 0, w, h)

                // Slow-breathing Living Expressive lavender-indigo nebula veil
                var breathe = 0.85 + 0.15 * Math.sin(scene.elapsedSec * 0.55)
                var neb = ctx.createRadialGradient(
                    w * 0.50, h * 0.36, 10,
                    w * 0.50, h * 0.36, Math.max(w, h) * 0.52
                )
                neb.addColorStop(0.0, "rgba(128, 102, 204, " + (0.14 * breathe).toFixed(3) + ")")
                neb.addColorStop(0.55, "rgba(92, 74, 156, " + (0.06 * breathe).toFixed(3) + ")")
                neb.addColorStop(1.0, "rgba(5, 5, 8, 0.0)")
                ctx.fillStyle = neb
                ctx.fillRect(0, 0, w, h)

                // Subtle warm horizon glow at bottom edge
                var horiz = ctx.createRadialGradient(
                    w * 0.50, h * 1.04, 10,
                    w * 0.50, h * 1.04, w * 0.62
                )
                horiz.addColorStop(0.0, "rgba(224, 118, 132, 0.09)")
                horiz.addColorStop(0.5, "rgba(160, 120, 210, 0.04)")
                horiz.addColorStop(1.0, "rgba(5, 5, 8, 0.0)")
                ctx.fillStyle = horiz
                ctx.fillRect(0, 0, w, h)
            }

            // 2. Fine ambient star dust
            for (var d = 0; d < scene.dustStars.length; d++) {
                var ds = scene.dustStars[d]
                var da = 0.22 + 0.38 * (0.5 + 0.5 * Math.sin(scene.elapsedSec * ds.speed + ds.phase))
                ctx.fillStyle = "rgba(245, 245, 250, " + da.toFixed(3) + ")"
                ctx.beginPath()
                ctx.arc(ds.x, ds.y, ds.r, 0, Math.PI * 2.0, false)
                ctx.fill()
            }

            // 3. Curated 5-Shape Living Expressive Celestial Stars
            for (var k = 0; k < scene.expressiveStars.length; k++) {
                var st = scene.expressiveStars[k]
                var tw = 0.45 + 0.55 * (0.5 + 0.5 * Math.sin(scene.elapsedSec * st.twinkleSpeed + st.phase))
                var rot = st.rot + scene.elapsedSec * st.rotSpeed
                ctx.save()
                ctx.globalAlpha = 0.35 + 0.55 * tw
                ctx.fillStyle = st.color
                Shapes.drawCuratedStar(ctx, st.shapeIdx, st.x, st.y, st.radius * (0.88 + 0.14 * tw), rot)
                ctx.restore()
            }

            // 4. Blaze Kinetic Rising White Dot-Matrix Firework Trails
            for (var r = 0; r < scene.rockets.length; r++) {
                var rk = scene.rockets[r]
                for (var t = 0; t < rk.trail.length; t++) {
                    var tp = rk.trail[t]
                    var frac = (t + 1) / rk.trail.length
                    ctx.fillStyle = "rgba(245, 245, 245, " + (0.14 + 0.72 * frac).toFixed(3) + ")"
                    ctx.beginPath()
                    ctx.arc(tp.x, tp.y, 1.4 + 1.4 * frac, 0, Math.PI * 2.0, false)
                    ctx.fill()
                }
                ctx.fillStyle = "#FFFFFF"
                ctx.beginPath()
                ctx.arc(rk.x, rk.y, 3.2, 0, Math.PI * 2.0, false)
                ctx.fill()
            }

            // 5. Blaze Kinetic Burst Circular Dot Particles
            for (var p = 0; p < scene.particles.length; p++) {
                var pt = scene.particles[p]
                var rem = 1.0 - (pt.life / pt.maxLife)
                var alpha = Math.max(0.0, Math.min(1.0, rem * rem))
                if (pt.ember) {
                    ctx.fillStyle = "rgba(224, 38, 38, " + alpha.toFixed(3) + ")"
                } else {
                    ctx.fillStyle = "rgba(245, 245, 245, " + alpha.toFixed(3) + ")"
                }
                ctx.beginPath()
                ctx.arc(pt.x, pt.y, pt.radius * (0.55 + 0.45 * rem), 0, Math.PI * 2.0, false)
                ctx.fill()
            }
        }
    }

    // Narrative Typography Layer (Centered, synced to 02:15+ musical accents)
    Item {
        anchors.centerIn: parent
        width: Math.min(parent.width * 0.86, 1120)
        height: 400

        // Beat 1 (t = 8.2s -> 13.7s): Emerges right into the cosmic echo after the 7.0s orchestral climax
        PoeticSentence {
            anchors.centerIn: parent
            width: parent.width
            words: ["Evren", "bir", "yaşına", "daha", "girdi..."]
            startSec: 8.2
            fadeOutStartSec: 12.6
            endSec: 13.8
            pixelSize: Math.max(28, Math.min(44, scene.width * 0.025))
            staggerSec: 0.13
        }

        // Beat 2 (t = 14.1s -> 20.9s): Enters right on the first deep resonant piano chord (14.1s)
        PoeticSentence {
            anchors.centerIn: parent
            width: parent.width
            words: ["Ancak", "sonsuzluk", "için", "yaş", "saymaya", "gerek", "var", "mı?"]
            startSec: 14.1
            fadeOutStartSec: 19.6
            endSec: 21.0
            pixelSize: Math.max(26, Math.min(42, scene.width * 0.024))
            staggerSec: 0.115
        }

        // Beat 3 Finale (t = 21.5s onward — STAYS OPEN until user clicks "Yeni bir yıla adım at" or presses Esc)
        Column {
            anchors.centerIn: parent
            width: parent.width
            spacing: 22

            // Enters right on the second emotional piano chord (21.5s) and stays visible
            PoeticSentence {
                width: parent.width
                words: ["Belki", "de", "asıl", "kutlama", "gözünün", "önündedir?"]
                startSec: 21.5
                fadeOutStartSec: -1
                endSec: -1
                pixelSize: Math.max(26, Math.min(40, scene.width * 0.023))
                staggerSec: 0.12
            }

            // Voice 2: Google Sans Flex Wide Kinetic Signature Headline (enters at 24.2s, stays visible)
            Item {
                id: punchlineWrap
                width: parent.width
                height: Math.max(42, punchlineText.implicitHeight + 12)
                readonly property real morphU: scene.morphProgress(scene.elapsedSec, 24.2, 1.45)
                readonly property real punchOpacity: scene.beatOpacity(scene.elapsedSec, 24.2, 25.4, -1, -1)
                readonly property real punchBlur: scene.beatBlur(scene.elapsedSec, 24.2, 25.3, -1, -1)

                Text {
                    id: punchlineText
                    anchors.centerIn: parent
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    text: "Blaze ile yeni bir yıla girdin, anı yaşa!"
                    color: "#EFE8FF"
                    opacity: punchlineWrap.punchOpacity
                    transform: [
                        Scale {
                            xScale: 0.90 + 0.10 * punchlineWrap.morphU
                            yScale: 0.96 + 0.04 * punchlineWrap.morphU
                            origin.x: punchlineText.width * 0.5
                            origin.y: punchlineText.height * 0.5
                        },
                        Translate {
                            y: (1.0 - punchlineWrap.morphU) * 10.0
                        }
                    ]
                    layer.enabled: !scene.reducedMotion && punchlineWrap.punchBlur > 0.01 && punchlineWrap.punchOpacity > 0.01
                    layer.effect: MultiEffect {
                        blurEnabled: true
                        blur: punchlineWrap.punchBlur
                        blurMax: 20
                    }
                    font.family: "Google Sans Flex"
                    font.pixelSize: Math.max(22, Math.min(30, scene.width * 0.017))
                    font.letterSpacing: (1.0 - punchlineWrap.morphU) * -0.8
                    font.variableAxes: ({
                        "slnt": -10.0,
                        "wdth": 136.1,
                        "wght": 1000.0,
                        "ROND": 46.0
                    })
                }
            }

            // Voice 3: Blaze Kinetic 5x7 Circular Dot-Matrix "2027" (ignites at 26.4s, stays visible)
            Column {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 8
                opacity: scene.beatOpacity(scene.elapsedSec, 26.4, 27.4, -1, -1)

                Canvas {
                    id: dotYearCanvas
                    width: 148
                    height: 38
                    anchors.horizontalCenter: parent.horizontalCenter
                    onPaint: {
                        var ctx = getContext("2d")
                        ctx.clearRect(0, 0, width, height)
                        var prog = scene.reducedMotion
                            ? 1.0
                            : scene.morphProgress(scene.elapsedSec, 26.4, 1.95)
                        Shapes.drawDotMatrixTextAnimated(
                            ctx,
                            String(scene.yearNumber),
                            width * 0.5,
                            height * 0.5,
                            4.2,
                            1.55,
                            "#F5F5F5",
                            "#E02626",
                            prog
                        )
                    }
                    Component.onCompleted: requestPaint()
                }

                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: scene.chapterTitle.toUpperCase()
                    color: "#9A9A9A"
                    font.family: "JetBrains Mono"
                    font.pixelSize: 11
                    font.weight: Font.Medium
                    font.letterSpacing: 3.4
                }

                // Subtle future-chapter horizon spoiler (enters right on the 28.5s final piano chord)
                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: 16
                    topPadding: 14
                    opacity: scene.beatOpacity(scene.elapsedSec, 28.5, 29.8, -1, -1) * 0.58

                    Text {
                        text: "2028: Beyond The Horizon."
                        color: "#8E8E98"
                        font.family: "JetBrains Mono"
                        font.pixelSize: 10
                        font.letterSpacing: 1.2
                    }
                    Text {
                        text: "·"
                        color: "#555562"
                        font.family: "JetBrains Mono"
                        font.pixelSize: 10
                    }
                    Text {
                        text: "2029: Another Dimension."
                        color: "#8E8E98"
                        font.family: "JetBrains Mono"
                        font.pixelSize: 10
                        font.letterSpacing: 1.2
                    }
                    Text {
                        text: "·"
                        color: "#555562"
                        font.family: "JetBrains Mono"
                        font.pixelSize: 10
                    }
                    Text {
                        text: "2030: S-Stella ?!?!"
                        color: "#D0BCFF"
                        font.family: "JetBrains Mono"
                        font.pixelSize: 10
                        font.letterSpacing: 1.2
                    }
                }
            }

            // Interactive Closing Action Button ("Yeni bir yıla adım at") — appears gently at 29.6s
            Item {
                id: btnWrap
                width: parent.width
                height: 68
                readonly property real btnOpacity: scene.beatOpacity(scene.elapsedSec, 29.6, 31.0, -1, -1)
                readonly property real btnU: scene.morphProgress(scene.elapsedSec, 29.6, 1.3)

                Rectangle {
                    id: stepButton
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom
                    width: btnLabel.implicitWidth + 56
                    height: 44
                    radius: 22
                    opacity: btnWrap.btnOpacity
                    visible: btnWrap.btnOpacity > 0.01
                    color: btnMouse.pressed
                        ? "rgba(239, 232, 255, 0.22)"
                        : (btnMouse.containsMouse ? "rgba(239, 232, 255, 0.14)" : "rgba(245, 245, 245, 0.08)")
                    border.width: 1
                    border.color: btnMouse.containsMouse
                        ? "rgba(208, 188, 255, 0.72)"
                        : "rgba(245, 245, 245, 0.28)"
                    transform: Translate {
                        y: (1.0 - btnWrap.btnU) * 10.0
                    }

                    Behavior on color {
                        ColorAnimation { duration: 160 }
                    }
                    Behavior on border.color {
                        ColorAnimation { duration: 160 }
                    }

                    Row {
                        anchors.centerIn: parent
                        spacing: 10

                        Rectangle {
                            width: 6
                            height: 6
                            radius: 3
                            anchors.verticalCenter: parent.verticalCenter
                            color: "#E02626"
                        }

                        Text {
                            id: btnLabel
                            text: "Yeni bir yıla adım at"
                            color: "#F5F5F5"
                            font.family: "Google Sans Flex"
                            font.pixelSize: 14
                            font.weight: Font.Medium
                            font.letterSpacing: 0.4
                        }
                    }

                    MouseArea {
                        id: btnMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: scene.finished()
                    }
                }
            }
        }
    }

    // Quiet bottom-right Esc whisper
    Text {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: 28
        anchors.bottomMargin: 22
        text: "ESC"
        color: "#F5F5F5"
        opacity: 0.34
        font.family: "JetBrains Mono"
        font.pixelSize: 10
        font.letterSpacing: 2.0
    }
}

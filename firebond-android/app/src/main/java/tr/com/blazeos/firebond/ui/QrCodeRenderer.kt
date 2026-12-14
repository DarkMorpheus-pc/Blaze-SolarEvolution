package tr.com.blazeos.firebond.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

data class QrMatrix(val size: Int, val modules: BooleanArray) {
    fun get(r: Int, c: Int): Boolean = modules[r * size + c]
}

object QrEncoder {
    private val specs = arrayOf(
        intArrayOf(26, 7, 1, 19, 0, 0),
        intArrayOf(44, 10, 1, 34, 0, 0),
        intArrayOf(70, 15, 1, 55, 0, 0),
        intArrayOf(100, 20, 1, 80, 0, 0),
        intArrayOf(134, 26, 1, 108, 0, 0),
        intArrayOf(172, 18, 2, 68, 0, 0),
        intArrayOf(196, 20, 2, 78, 0, 0),
        intArrayOf(242, 24, 2, 97, 0, 0),
        intArrayOf(292, 30, 2, 116, 0, 0),
        intArrayOf(346, 18, 2, 68, 2, 69),
    )

    private val alignPos = arrayOf(
        intArrayOf(),
        intArrayOf(6, 18),
        intArrayOf(6, 22),
        intArrayOf(6, 26),
        intArrayOf(6, 30),
        intArrayOf(6, 34),
        intArrayOf(6, 22, 38),
        intArrayOf(6, 24, 42),
        intArrayOf(6, 26, 46),
        intArrayOf(6, 28, 50),
    )

    fun encode(data: ByteArray): QrMatrix {
        require(data.isNotEmpty()) { "QR payload empty" }
        var verIdx = 9
        for (i in specs.indices) {
            val totalCw = specs[i][2] * specs[i][3] + specs[i][4] * specs[i][5]
            val ccBits = if (i < 9) 8 else 16
            val needCw = (4 + ccBits + data.size * 8 + 7) / 8
            if (needCw <= totalCw) {
                verIdx = i
                break
            }
        }
        val ver = verIdx + 1
        val ecPerBlock = specs[verIdx][1]
        val g1n = specs[verIdx][2]; val g1d = specs[verIdx][3]
        val g2n = specs[verIdx][4]; val g2d = specs[verIdx][5]
        val totalDataCw = g1n * g1d + g2n * g2d
        val ccBits = if (ver <= 9) 8 else 16
        val capBytes = (totalDataCw * 8 - 4 - ccBits) / 8
        require(data.size <= capBytes) { "QR data too long (${data.size} > $capBytes)" }

        val bits = ArrayList<Boolean>(totalDataCw * 8)
        fun push(v: Int, cnt: Int) {
            for (b in (cnt - 1) downTo 0) bits.add(((v ushr b) and 1) == 1)
        }
        push(0b0100, 4)
        push(data.size, ccBits)
        for (b in data) push(b.toInt() and 0xff, 8)
        push(0, minOf(4, totalDataCw * 8 - bits.size))
        while (bits.size % 8 != 0) bits.add(false)

        val cws = ArrayList<Int>(totalDataCw)
        for (p in bits.indices step 8) {
            var byte = 0
            for (k in 0 until 8) byte = (byte shl 1) or if (bits[p + k]) 1 else 0
            cws.add(byte)
        }
        var toggle = false
        while (cws.size < totalDataCw) {
            cws.add(if (toggle) 0x11 else 0xec)
            toggle = !toggle
        }

        val log = IntArray(256)
        val exp = IntArray(512)
        var x = 1
        for (i in 0 until 255) {
            exp[i] = x; exp[i + 255] = x; log[x] = i
            x = x shl 1
            if ((x and 0x100) != 0) x = x xor 0x11d
        }
        fun gfMul(a: Int, b: Int) = if (a == 0 || b == 0) 0 else exp[log[a] + log[b]]
        fun rsRem(blk: IntArray): IntArray {
            var gen = intArrayOf(1)
            for (i in 0 until ecPerBlock) {
                val nxt = IntArray(gen.size + 1)
                for (j in gen.indices) {
                    nxt[j] = nxt[j] xor gen[j]
                    nxt[j + 1] = nxt[j + 1] xor gfMul(gen[j], exp[i])
                }
                gen = nxt
            }
            val buf = IntArray(blk.size + ecPerBlock)
            System.arraycopy(blk, 0, buf, 0, blk.size)
            for (i in blk.indices) {
                val f = buf[i]
                if (f != 0) {
                    for (j in 1 until gen.size) buf[i + j] = buf[i + j] xor gfMul(gen[j], f)
                }
            }
            return buf.copyOfRange(blk.size, buf.size)
        }

        val dataBlocks = ArrayList<IntArray>()
        val ecBlocks = ArrayList<IntArray>()
        var pos = 0
        repeat(g1n) {
            val blk = IntArray(g1d) { cws[pos + it] }; pos += g1d
            dataBlocks.add(blk); ecBlocks.add(rsRem(blk))
        }
        repeat(g2n) {
            val blk = IntArray(g2d) { cws[pos + it] }; pos += g2d
            dataBlocks.add(blk); ecBlocks.add(rsRem(blk))
        }

        val finalCws = ArrayList<Int>()
        val maxData = dataBlocks.maxOf { it.size }
        for (i in 0 until maxData) for (b in dataBlocks) if (i < b.size) finalCws.add(b[i])
        for (i in 0 until ecPerBlock) for (b in ecBlocks) if (i < b.size) finalCws.add(b[i])

        val stream = ArrayList<Boolean>(finalCws.size * 8 + 7)
        for (cw in finalCws) for (b in 7 downTo 0) stream.add(((cw ushr b) and 1) == 1)

        val size = 17 + 4 * ver
        val grid = IntArray(size * size)
        val res = BooleanArray(size * size)

        fun finder(top: Int, left: Int) {
            for (dr in -1..7) for (dc in -1..7) {
                val rr = top + dr; val cc = left + dc
                if (rr in 0 until size && cc in 0 until size) {
                    val dark = dr in 0..6 && dc in 0..6 &&
                        (dr == 0 || dr == 6 || dc == 0 || dc == 6 || (dr in 2..4 && dc in 2..4))
                    grid[rr * size + cc] = if (dark) 1 else 0
                    res[rr * size + cc] = true
                }
            }
        }
        finder(0, 0); finder(0, size - 7); finder(size - 7, 0)

        for (i in 8 until (size - 8)) {
            val d = if (i % 2 == 0) 1 else 0
            if (!res[6 * size + i]) { grid[6 * size + i] = d; res[6 * size + i] = true }
            if (!res[i * size + 6]) { grid[i * size + 6] = d; res[i * size + 6] = true }
        }
        for (r in alignPos[verIdx]) for (c in alignPos[verIdx]) {
            if ((r < 9 && c < 9) || (r < 9 && c >= size - 9) || (r >= size - 9 && c < 9)) continue
            for (dr in -2..2) for (dc in -2..2) {
                val dark = kotlin.math.abs(dr) == 2 || kotlin.math.abs(dc) == 2 || (dr == 0 && dc == 0)
                grid[(r + dr) * size + (c + dc)] = if (dark) 1 else 0
                res[(r + dr) * size + (c + dc)] = true
            }
        }
        for (i in 0 until 9) { res[8 * size + i] = true; res[i * size + 8] = true }
        for (i in (size - 8) until size) { res[8 * size + i] = true; res[i * size + 8] = true }
        res[(size - 8) * size + 8] = true

        if (ver >= 7) {
            var vb = ver shl 12
            for (s in 5 downTo 0) if (((vb ushr (s + 12)) and 1) != 0) vb = vb xor (0x1f25 shl s)
            val vinfo = (ver shl 12) or vb
            for (i in 0 until 18) {
                val d = if (((vinfo ushr i) and 1) == 1) 1 else 0
                val a = i / 3; val b = size - 11 + (i % 3)
                grid[a * size + b] = d; res[a * size + b] = true
                grid[b * size + a] = d; res[b * size + a] = true
            }
        }

        var bitIdx = 0; var col = size - 1; var up = true
        while (col > 0) {
            if (col == 6) col -= 1
            for (s in 0 until size) {
                val r = if (up) size - 1 - s else s
                for (dc in 0..1) {
                    val cc = col - dc
                    if (!res[r * size + cc]) {
                        val b = if (bitIdx < stream.size) stream[bitIdx++] else false
                        grid[r * size + cc] = if (b) 1 else 0
                    }
                }
            }
            up = !up; col -= 2
        }

        var best = BooleanArray(size * size)
        var bestScore = Int.MAX_VALUE
        for (mask in 0 until 8) {
            val cand = BooleanArray(size * size)
            for (r in 0 until size) for (c in 0 until size) {
                val idx = r * size + c
                var v = grid[idx] == 1
                if (!res[idx]) {
                    val flip = when (mask) {
                        0 -> (r + c) % 2 == 0
                        1 -> r % 2 == 0
                        2 -> c % 3 == 0
                        3 -> (r + c) % 3 == 0
                        4 -> ((r / 2) + (c / 3)) % 2 == 0
                        5 -> ((r * c) % 2) + ((r * c) % 3) == 0
                        6 -> (((r * c) % 2) + ((r * c) % 3)) % 2 == 0
                        else -> (((r + c) % 2) + ((r * c) % 3)) % 2 == 0
                    }
                    if (flip) v = !v
                }
                cand[idx] = v
            }
            var rem = ((0b01 shl 3) or mask) shl 10
            for (s in 4 downTo 0) if (((rem ushr (s + 10)) and 1) != 0) rem = rem xor (0x537 shl s)
            val fmt = ((((0b01 shl 3) or mask) shl 10) or rem) xor 0x5412
            for (i in 0 until 15) {
                val d = ((fmt ushr i) and 1) == 1
                val hc = if (i < 6) i else if (i == 6) 7 else if (i == 7) 8 else size - (15 - i)
                cand[8 * size + hc] = d
                val vr = if (i < 7) size - 1 - i else if (i == 7) 8 else if (i == 8) 7 else 14 - i
                cand[vr * size + 8] = d
            }
            cand[(size - 8) * size + 8] = true

            var score = 0
            for (r in 0 until size) {
                var run = 1; var last = cand[r * size]
                for (c in 1 until size) {
                    val cur = cand[r * size + c]
                    if (cur == last) run++ else { if (run >= 5) score += 3 + (run - 5); run = 1; last = cur }
                }
                if (run >= 5) score += 3 + (run - 5)
            }
            if (score < bestScore) { bestScore = score; best = cand }
        }
        return QrMatrix(size, best)
    }
}

@Composable
fun FireBondQrCode(payload: String, boxSize: Dp = 200.dp) {
    val qr = runCatching { QrEncoder.encode(payload.toByteArray(Charsets.UTF_8)) }.getOrNull()
    Box(
        modifier = Modifier
            .size(boxSize)
            .clip(RoundedCornerShape(18.dp))
            .background(Color(0xFFFDFCFB))
            .padding(12.dp)
    ) {
        if (qr != null) {
            Canvas(modifier = Modifier.size(boxSize - 24.dp)) {
                val cell = size.width / qr.size.toFloat()
                for (r in 0 until qr.size) {
                    for (c in 0 until qr.size) {
                        if (qr.get(r, c)) {
                            drawRect(
                                color = Color(0xFF10131C),
                                topLeft = Offset(c * cell, r * cell),
                                size = Size(cell + 0.4f, cell + 0.4f),
                            )
                        }
                    }
                }
            }
        }
    }
}

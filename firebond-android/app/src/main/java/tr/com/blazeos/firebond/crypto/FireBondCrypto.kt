package tr.com.blazeos.firebond.crypto

import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/**
 * Pure-Kotlin cryptographic primitives matching `solarui/crates/blaze-firebond/src/crypto.rs`
 * and `protocol.rs` byte-for-byte:
 * - FIPS 180-4 SHA-256
 * - RFC 2104 HMAC-SHA256 & RFC 5869 HKDF-SHA256
 * - RFC 7748 X25519 (constant-time 16-limb Curve25519 Montgomery ladder)
 * - RFC 7539 ChaCha20-Poly1305 AEAD
 * - 6-digit SAS, Rolling 15-min Privacy Beacon, Zero-Knowledge RelayEnvelope, LZ-Fast
 */
object FireBondCrypto {
    private val csprng = SecureRandom()
    val X25519_BASEPOINT: ByteArray = ByteArray(32).also { it[0] = 9 }
    const val BEACON_EPOCH_SECS: Long = 900L

    fun randomBytes(len: Int): ByteArray {
        val out = ByteArray(len)
        csprng.nextBytes(out)
        return out
    }

    fun ctEq(a: ByteArray, b: ByteArray): Boolean {
        if (a.size != b.size) return false
        var diff = 0
        for (i in a.indices) {
            diff = diff or ((a[i].toInt() xor b[i].toInt()) and 0xff)
        }
        return diff == 0
    }

    fun zeroize(buf: ByteArray) {
        buf.fill(0)
    }

    fun hexEncode(bytes: ByteArray): String {
        val hex = "0123456789abcdef"
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xff
            sb.append(hex[v ushr 4])
            sb.append(hex[v and 0x0f])
        }
        return sb.toString()
    }

    fun hexDecode(raw: String): ByteArray {
        val clean = raw.trim()
        require(clean.length % 2 == 0) { "Odd hex length" }
        val out = ByteArray(clean.length / 2)
        for (i in out.indices) {
            val hi = clean[i * 2].digitToInt(16)
            val lo = clean[i * 2 + 1].digitToInt(16)
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    fun sha256(data: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-256").digest(data)

    fun hmacSha256(key: ByteArray, msg: ByteArray): ByteArray {
        val effKey = if (key.isEmpty()) ByteArray(1) else key
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(effKey, "HmacSHA256"))
        return mac.doFinal(msg)
    }

    fun hkdfExtract(salt: ByteArray, ikm: ByteArray): ByteArray {
        val effSalt = if (salt.isEmpty()) ByteArray(32) else salt
        return hmacSha256(effSalt, ikm)
    }

    fun hkdfExpand(prk: ByteArray, info: ByteArray, length: Int): ByteArray {
        require(prk.size == 32) { "HKDF PRK must be 32 bytes" }
        require(length <= 255 * 32) { "HKDF output length > 8160 bytes" }
        val out = ByteArray(length)
        var prev = ByteArray(0)
        var offset = 0
        var counter = 1
        while (offset < length) {
            val input = ByteArray(prev.size + info.size + 1)
            System.arraycopy(prev, 0, input, 0, prev.size)
            System.arraycopy(info, 0, input, prev.size, info.size)
            input[prev.size + info.size] = counter.toByte()
            val t = hmacSha256(prk, input)
            val take = minOf(length - offset, 32)
            System.arraycopy(t, 0, out, offset, take)
            prev = t
            offset += take
            counter += 1
        }
        zeroize(prev)
        return out
    }

    fun deriveSasCode(sharedSecret: ByteArray, transcript: ByteArray): String {
        val prk = hkdfExtract("firebond-sas-salt-v1".toByteArray(Charsets.UTF_8), sharedSecret)
        val prefix = "firebond-sas-v1:".toByteArray(Charsets.UTF_8)
        val info = ByteArray(prefix.size + transcript.size)
        System.arraycopy(prefix, 0, info, 0, prefix.size)
        System.arraycopy(transcript, 0, info, prefix.size, transcript.size)
        val out = hkdfExpand(prk, info, 4)
        zeroize(prk)
        val rawU32 = ((out[0].toLong() and 0xffL) shl 24) or
            ((out[1].toLong() and 0xffL) shl 16) or
            ((out[2].toLong() and 0xffL) shl 8) or
            (out[3].toLong() and 0xffL)
        val num = rawU32 % 1_000_000L
        return String.format(java.util.Locale.US, "%06d", num)
    }

    // ------------------------------------------------------------------------
    // RFC 7748 X25519 (Constant-Time 16-limb Curve25519 Montgomery Ladder)
    // ------------------------------------------------------------------------

    private fun feOne(): LongArray = LongArray(16).also { it[0] = 1L }

    private fun feFromBytes(s: ByteArray): LongArray {
        val o = LongArray(16)
        for (i in 0 until 16) {
            o[i] = ((s[2 * i].toInt() and 0xff) or ((s[2 * i + 1].toInt() and 0xff) shl 8)).toLong()
        }
        o[15] = o[15] and 0x7fffL
        return o
    }

    private fun carry25519(o: LongArray) {
        for (i in 0 until 16) {
            val c = o[i] shr 16
            o[i] -= c shl 16
            if (i < 15) {
                o[i + 1] += c
            } else {
                o[0] += c * 38L
            }
        }
    }

    private fun feAdd(a: LongArray, b: LongArray): LongArray {
        val o = LongArray(16)
        for (i in 0 until 16) o[i] = a[i] + b[i]
        return o
    }

    private fun feSub(a: LongArray, b: LongArray): LongArray {
        val o = LongArray(16)
        for (i in 0 until 16) o[i] = a[i] - b[i]
        return o
    }

    private fun feMul(a: LongArray, b: LongArray): LongArray {
        val t = LongArray(31)
        for (i in 0 until 16) {
            for (j in 0 until 16) {
                t[i + j] += a[i] * b[j]
            }
        }
        for (i in 0 until 15) {
            t[i] += 38L * t[i + 16]
        }
        val o = LongArray(16)
        System.arraycopy(t, 0, o, 0, 16)
        carry25519(o)
        carry25519(o)
        return o
    }

    private fun feSq(a: LongArray): LongArray = feMul(a, a)

    private fun feCswap(p: LongArray, q: LongArray, b: Long) {
        val c = (b - 1L).inv()
        for (i in 0 until 16) {
            val t = c and (p[i] xor q[i])
            p[i] = p[i] xor t
            q[i] = q[i] xor t
        }
    }

    private fun feInv(i: LongArray): LongArray {
        var c = i.copyOf()
        for (a in 253 downTo 0) {
            c = feSq(c)
            if (a != 2 && a != 4) {
                c = feMul(c, i)
            }
        }
        return c
    }

    private fun feToBytes(n: LongArray): ByteArray {
        val t = n.copyOf()
        carry25519(t)
        carry25519(t)
        carry25519(t)

        val m = LongArray(16)
        repeat(2) {
            m[0] = t[0] - 0xffedL
            for (i in 1 until 15) {
                m[i] = t[i] - 0xffffL - ((m[i - 1] shr 16) and 1L)
                m[i - 1] = m[i - 1] and 0xffffL
            }
            m[15] = t[15] - 0x7fffL - ((m[14] shr 16) and 1L)
            val b = (m[15] shr 16) and 1L
            m[14] = m[14] and 0xffffL
            feCswap(t, m, 1L - b)
        }
        val out = ByteArray(32)
        for (i in 0 until 16) {
            out[2 * i] = (t[i] and 0xffL).toByte()
            out[2 * i + 1] = ((t[i] shr 8) and 0xffL).toByte()
        }
        return out
    }

    fun x25519(scalar: ByteArray, uCoord: ByteArray): ByteArray {
        require(scalar.size == 32 && uCoord.size == 32)
        val z = scalar.copyOf()
        z[0] = (z[0].toInt() and 248).toByte()
        z[31] = ((z[31].toInt() and 127) or 64).toByte()

        val x = feFromBytes(uCoord)
        var a = feOne()
        var b = x.copyOf()
        var c = LongArray(16)
        var d = feOne()
        val a24 = LongArray(16).also {
            it[0] = 0xdb41L
            it[1] = 1L
        }

        for (i in 254 downTo 0) {
            val r = (((z[i ushr 3].toInt() and 0xff) ushr (i and 7)) and 1).toLong()
            feCswap(a, b, r)
            feCswap(c, d, r)

            val e = feAdd(a, c)
            a = feSub(a, c)
            c = feAdd(b, d)
            b = feSub(b, d)
            d = feSq(e)
            val f = feSq(a)
            a = feMul(c, a)
            c = feMul(b, e)
            val e2 = feAdd(a, c)
            a = feSub(a, c)
            b = feSq(a)
            c = feSub(d, f)
            a = feMul(c, a24)
            a = feAdd(a, d)
            c = feMul(c, a)
            a = feMul(d, f)
            d = feMul(b, x)
            b = feSq(e2)

            feCswap(a, b, r)
            feCswap(c, d, r)
        }
        val cInv = feInv(c)
        val res = feMul(a, cInv)
        return feToBytes(res)
    }

    fun x25519Keypair(): Pair<ByteArray, ByteArray> {
        val sec = randomBytes(32)
        val pub = x25519(sec, X25519_BASEPOINT)
        return sec to pub
    }

    fun x25519DiffieHellman(secret: ByteArray, peerPublic: ByteArray): ByteArray {
        val shared = x25519(secret, peerPublic)
        require(!ctEq(shared, ByteArray(32))) { "Rejected low-order X25519 public key" }
        return shared
    }

    // ------------------------------------------------------------------------
    // RFC 7539 ChaCha20-Poly1305 AEAD
    // ------------------------------------------------------------------------

    private fun le32(b: ByteArray, off: Int): Int =
        (b[off].toInt() and 0xff) or
            ((b[off + 1].toInt() and 0xff) shl 8) or
            ((b[off + 2].toInt() and 0xff) shl 16) or
            ((b[off + 3].toInt() and 0xff) shl 24)

    private fun putLe32(dst: ByteArray, off: Int, v: Int) {
        dst[off] = (v and 0xff).toByte()
        dst[off + 1] = ((v ushr 8) and 0xff).toByte()
        dst[off + 2] = ((v ushr 16) and 0xff).toByte()
        dst[off + 3] = ((v ushr 24) and 0xff).toByte()
    }

    private fun rotl32(v: Int, bits: Int): Int = (v shl bits) or (v ushr (32 - bits))

    private fun chachaQr(s: IntArray, a: Int, b: Int, c: Int, d: Int) {
        s[a] = s[a] + s[b]; s[d] = rotl32(s[d] xor s[a], 16)
        s[c] = s[c] + s[d]; s[b] = rotl32(s[b] xor s[c], 12)
        s[a] = s[a] + s[b]; s[d] = rotl32(s[d] xor s[a], 8)
        s[c] = s[c] + s[d]; s[b] = rotl32(s[b] xor s[c], 7)
    }

    private fun chacha20Block(key: ByteArray, counter: Int, nonce: ByteArray): ByteArray {
        val init = IntArray(16)
        init[0] = 0x61707865
        init[1] = 0x3320646e
        init[2] = 0x79622d32
        init[3] = 0x6b206574
        for (i in 0 until 8) init[4 + i] = le32(key, i * 4)
        init[12] = counter
        init[13] = le32(nonce, 0)
        init[14] = le32(nonce, 4)
        init[15] = le32(nonce, 8)

        val x = init.copyOf()
        repeat(10) {
            chachaQr(x, 0, 4, 8, 12)
            chachaQr(x, 1, 5, 9, 13)
            chachaQr(x, 2, 6, 10, 14)
            chachaQr(x, 3, 7, 11, 15)
            chachaQr(x, 0, 5, 10, 15)
            chachaQr(x, 1, 6, 11, 12)
            chachaQr(x, 2, 7, 8, 13)
            chachaQr(x, 3, 4, 9, 14)
        }
        val out = ByteArray(64)
        for (i in 0 until 16) putLe32(out, i * 4, x[i] + init[i])
        return out
    }

    private fun chacha20Xor(key: ByteArray, startCounter: Int, nonce: ByteArray, data: ByteArray): ByteArray {
        val out = data.copyOf()
        var ctr = startCounter
        var pos = 0
        while (pos < out.size) {
            val ks = chacha20Block(key, ctr, nonce)
            val take = minOf(64, out.size - pos)
            for (i in 0 until take) {
                out[pos + i] = (out[pos + i].toInt() xor ks[i].toInt()).toByte()
            }
            pos += take
            ctr += 1
        }
        return out
    }

    private fun poly1305Mac(key: ByteArray, msg: ByteArray): ByteArray {
        val t0 = le32(key, 0).toLong() and 0xffffffffL
        val t1 = le32(key, 4).toLong() and 0xffffffffL
        val t2 = le32(key, 8).toLong() and 0xffffffffL
        val t3 = le32(key, 12).toLong() and 0xffffffffL

        val r0 = t0 and 0x03ffffffL
        val r1 = ((t0 ushr 26) or (t1 shl 6)) and 0x03ffff03L
        val r2 = ((t1 ushr 20) or (t2 shl 12)) and 0x03ffc0ffL
        val r3 = ((t2 ushr 14) or (t3 shl 18)) and 0x03f03fffL
        val r4 = (t3 ushr 8) and 0x000fffffL

        val s1 = r1 * 5L
        val s2 = r2 * 5L
        val s3 = r3 * 5L
        val s4 = r4 * 5L

        var h0 = 0L; var h1 = 0L; var h2 = 0L; var h3 = 0L; var h4 = 0L

        var pos = 0
        while (pos < msg.size) {
            val take = minOf(16, msg.size - pos)
            val block = ByteArray(17)
            System.arraycopy(msg, pos, block, 0, take)
            block[take] = 1
            pos += take

            val b0 = le32(block, 0).toLong() and 0xffffffffL
            val b1 = le32(block, 4).toLong() and 0xffffffffL
            val b2 = le32(block, 8).toLong() and 0xffffffffL
            val b3 = le32(block, 12).toLong() and 0xffffffffL
            val hibit = (block[16].toLong() and 0xffL) shl 24

            h0 += b0 and 0x03ffffffL
            h1 += ((b0 ushr 26) or (b1 shl 6)) and 0x03ffffffL
            h2 += ((b1 ushr 20) or (b2 shl 12)) and 0x03ffffffL
            h3 += ((b2 ushr 14) or (b3 shl 18)) and 0x03ffffffL
            h4 += (b3 ushr 8) or hibit

            val d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1
            var d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2
            var d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3
            var d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4
            var d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0

            var c = d0 ushr 26; h0 = d0 and 0x03ffffffL
            d1 += c; c = d1 ushr 26; h1 = d1 and 0x03ffffffL
            d2 += c; c = d2 ushr 26; h2 = d2 and 0x03ffffffL
            d3 += c; c = d3 ushr 26; h3 = d3 and 0x03ffffffL
            d4 += c; c = d4 ushr 26; h4 = d4 and 0x03ffffffL
            h0 += c * 5L; c = h0 ushr 26; h0 = h0 and 0x03ffffffL
            h1 += c
        }

        var c = h1 ushr 26; h1 = h1 and 0x03ffffffL; h2 += c
        c = h2 ushr 26; h2 = h2 and 0x03ffffffL; h3 += c
        c = h3 ushr 26; h3 = h3 and 0x03ffffffL; h4 += c
        c = h4 ushr 26; h4 = h4 and 0x03ffffffL
        h0 += c * 5L; c = h0 ushr 26; h0 = h0 and 0x03ffffffL; h1 += c

        var g0 = h0 + 5L; c = g0 ushr 26; g0 = g0 and 0x03ffffffL
        var g1 = h1 + c; c = g1 ushr 26; g1 = g1 and 0x03ffffffL
        var g2 = h2 + c; c = g2 ushr 26; g2 = g2 and 0x03ffffffL
        var g3 = h3 + c; c = g3 ushr 26; g3 = g3 and 0x03ffffffL
        val g4 = h4 + c - (1L shl 26)

        val mask = (g4 ushr 63) - 1L
        val nmask = mask.inv()
        h0 = (h0 and nmask) or (g0 and mask)
        h1 = (h1 and nmask) or (g1 and mask)
        h2 = (h2 and nmask) or (g2 and mask)
        h3 = (h3 and nmask) or (g3 and mask)
        h4 = (h4 and nmask) or (g4 and mask)

        var f0 = (h0 or (h1 shl 26)) and 0xffffffffL
        var f1 = ((h1 ushr 6) or (h2 shl 20)) and 0xffffffffL
        var f2 = ((h2 ushr 12) or (h3 shl 14)) and 0xffffffffL
        var f3 = ((h3 ushr 18) or (h4 shl 8)) and 0xffffffffL

        f0 += le32(key, 16).toLong() and 0xffffffffL
        f1 += (le32(key, 20).toLong() and 0xffffffffL) + (f0 ushr 32)
        f2 += (le32(key, 24).toLong() and 0xffffffffL) + (f1 ushr 32)
        f3 += (le32(key, 28).toLong() and 0xffffffffL) + (f2 ushr 32)

        val tag = ByteArray(16)
        putLe32(tag, 0, f0.toInt())
        putLe32(tag, 4, f1.toInt())
        putLe32(tag, 8, f2.toInt())
        putLe32(tag, 12, f3.toInt())
        return tag
    }

    private fun poly1305AeadInput(aad: ByteArray, ct: ByteArray): ByteArray {
        val aadPad = (16 - (aad.size % 16)) % 16
        val ctPad = (16 - (ct.size % 16)) % 16
        val buf = ByteArray(aad.size + aadPad + ct.size + ctPad + 16)
        System.arraycopy(aad, 0, buf, 0, aad.size)
        val ctOff = aad.size + aadPad
        System.arraycopy(ct, 0, buf, ctOff, ct.size)
        val lenOff = ctOff + ct.size + ctPad
        val aadLen = aad.size.toLong()
        val ctLen = ct.size.toLong()
        for (i in 0 until 8) {
            buf[lenOff + i] = ((aadLen ushr (i * 8)) and 0xffL).toByte()
            buf[lenOff + 8 + i] = ((ctLen ushr (i * 8)) and 0xffL).toByte()
        }
        return buf
    }

    fun chacha20Poly1305Seal(
        key: ByteArray,
        nonce: ByteArray,
        aad: ByteArray,
        plaintext: ByteArray
    ): Pair<ByteArray, ByteArray> {
        require(key.size == 32 && nonce.size == 12)
        val polyKey = chacha20Block(key, 0, nonce).copyOfRange(0, 32)
        val ct = chacha20Xor(key, 1, nonce, plaintext)
        val tag = poly1305Mac(polyKey, poly1305AeadInput(aad, ct))
        zeroize(polyKey)
        return ct to tag
    }

    fun chacha20Poly1305Open(
        key: ByteArray,
        nonce: ByteArray,
        aad: ByteArray,
        ciphertext: ByteArray,
        tag: ByteArray
    ): ByteArray {
        require(key.size == 32 && nonce.size == 12 && tag.size == 16)
        val polyKey = chacha20Block(key, 0, nonce).copyOfRange(0, 32)
        val expected = poly1305Mac(polyKey, poly1305AeadInput(aad, ciphertext))
        zeroize(polyKey)
        require(ctEq(expected, tag)) { "ChaCha20-Poly1305 authentication failed" }
        return chacha20Xor(key, 1, nonce, ciphertext)
    }

    // ------------------------------------------------------------------------
    // Rolling Beacon & Zero-Knowledge Relay Mailbox / AEAD
    // ------------------------------------------------------------------------

    fun beaconTagForEpoch(pairRootKey: ByteArray, epoch: Long, nonce16: ByteArray): ByteArray {
        val prefix = "firebond-beacon-v1:".toByteArray(Charsets.UTF_8)
        val msg = ByteArray(prefix.size + 8 + 16)
        System.arraycopy(prefix, 0, msg, 0, prefix.size)
        for (i in 0 until 8) {
            msg[prefix.size + i] = ((epoch ushr ((7 - i) * 8)) and 0xffL).toByte()
        }
        System.arraycopy(nonce16, 0, msg, prefix.size + 8, 16)
        return hmacSha256(pairRootKey, msg).copyOfRange(0, 16)
    }

    fun deriveRelayMailbox(pairRootKey: ByteArray, recipientPeerId: String): Pair<String, String> {
        val prk = hkdfExtract("firebond-relay-salt-v1".toByteArray(Charsets.UTF_8), pairRootKey)
        val secret = hkdfExpand(prk, "firebond-relay-secret-v1:$recipientPeerId".toByteArray(Charsets.UTF_8), 32)
        zeroize(prk)
        val prefix = "fb-mb-id-v1:".toByteArray(Charsets.UTF_8)
        val preimage = ByteArray(prefix.size + 32)
        System.arraycopy(prefix, 0, preimage, 0, prefix.size)
        System.arraycopy(secret, 0, preimage, prefix.size, 32)
        val idHash = sha256(preimage)
        val mailboxId = hexEncode(idHash.copyOfRange(0, 16))
        val secretHex = hexEncode(secret)
        zeroize(secret)
        return mailboxId to secretHex
    }

    fun deriveSenderTag(pairRootKey: ByteArray, senderDeviceId: String): String {
        val mac = hmacSha256(pairRootKey, "fb-sender-tag-v1:$senderDeviceId".toByteArray(Charsets.UTF_8))
        return hexEncode(mac.copyOfRange(0, 8))
    }

    fun deriveRelayAeadKey(pairRootKey: ByteArray, mailboxId: String): ByteArray {
        val prk = hkdfExtract("firebond-relay-salt-v1".toByteArray(Charsets.UTF_8), pairRootKey)
        val key = hkdfExpand(prk, "firebond-relay-aead-v1:$mailboxId".toByteArray(Charsets.UTF_8), 32)
        zeroize(prk)
        return key
    }

    fun relayEnvelopeAad(mailboxId: String, senderTag: String, envelopeId: String): ByteArray =
        "fb-relay-env-v1:$mailboxId:$senderTag:$envelopeId".toByteArray(Charsets.UTF_8)

    // ------------------------------------------------------------------------
    // Adaptive LZ-Fast Compression (exact wire match to `protocol.rs`)
    // ------------------------------------------------------------------------

    fun lzFastDecompress(data: ByteArray, maxOutput: Int): ByteArray {
        require(data.size >= 4) { "Truncated compressed chunk header" }
        val expectedLen = le32(data, 0)
        require(expectedLen in 0..maxOutput) { "Decompressed chunk length exceeds safety cap" }
        val out = ByteArray(expectedLen)
        var outLen = 0
        var pos = 4
        while (pos < data.size) {
            val token = data[pos++].toInt() and 0xff
            if ((token and 0x80) == 0) {
                require(token in 1..(data.size - pos) && outLen + token <= expectedLen) {
                    "Corrupt LZ literal run"
                }
                System.arraycopy(data, pos, out, outLen, token)
                pos += token
                outLen += token
            } else {
                val mlen = (token and 0x7f) + 3
                require(pos + 2 <= data.size) { "Truncated LZ match offset" }
                val dist = (data[pos].toInt() and 0xff) or ((data[pos + 1].toInt() and 0xff) shl 8)
                pos += 2
                require(dist in 1..outLen && outLen + mlen <= expectedLen) {
                    "Corrupt LZ back-reference"
                }
                for (k in 0 until mlen) {
                    out[outLen] = out[outLen - dist]
                    outLen += 1
                }
            }
        }
        require(outLen == expectedLen) { "LZ output length mismatch" }
        return out
    }

    fun lzFastCompress(input: ByteArray): ByteArray {
        val out = java.io.ByteArrayOutputStream(input.size / 2 + 16)
        val hdr = ByteArray(4)
        putLe32(hdr, 0, input.size)
        out.write(hdr)

        val table = IntArray(4096) { -1 }
        var i = 0
        var litStart = 0

        fun flushLiterals(start: Int, end: Int) {
            var p = start
            while (p < end) {
                val take = minOf(end - p, 127)
                out.write(take)
                out.write(input, p, take)
                p += take
            }
        }

        while (i + 4 <= input.size) {
            val key = le32(input, i)
            val h = ((key.toLong() * 2654435761L).toInt() ushr 20) and 4095
            val cand = table[h]
            table[h] = i
            if (cand >= 0) {
                val dist = i - cand
                if (dist in 1..65535 &&
                    input[cand] == input[i] &&
                    input[cand + 1] == input[i + 1] &&
                    input[cand + 2] == input[i + 2] &&
                    input[cand + 3] == input[i + 3]
                ) {
                    var mlen = 4
                    val maxMlen = minOf(input.size - i, 130)
                    while (mlen < maxMlen && input[cand + mlen] == input[i + mlen]) {
                        mlen++
                    }
                    if (litStart < i) flushLiterals(litStart, i)
                    out.write(0x80 or (mlen - 3))
                    out.write(dist and 0xff)
                    out.write((dist ushr 8) and 0xff)
                    i += mlen
                    litStart = i
                    continue
                }
            }
            i += 1
        }
        if (litStart < input.size) flushLiterals(litStart, input.size)
        return out.toByteArray()
    }
}

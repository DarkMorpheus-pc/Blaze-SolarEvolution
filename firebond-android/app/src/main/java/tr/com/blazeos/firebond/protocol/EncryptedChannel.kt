package tr.com.blazeos.firebond.protocol

import org.json.JSONArray
import org.json.JSONObject
import tr.com.blazeos.firebond.crypto.FireBondCrypto
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.InputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder

data class AiDigestItem(
    val source: String,
    val title: String,
    val detail: String,
    val timestamp: String = "",
    val priority: String = "normal",
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("source", source)
        put("title", title)
        put("detail", detail)
        put("timestamp", timestamp)
        put("priority", priority)
    }

    companion object {
        fun fromJson(obj: JSONObject): AiDigestItem = AiDigestItem(
            source = obj.optString("source", ""),
            title = obj.optString("title", ""),
            detail = obj.optString("detail", ""),
            timestamp = obj.optString("timestamp", ""),
            priority = obj.optString("priority", "normal"),
        )
    }
}

sealed class FireBondMessage {
    abstract fun toJson(): JSONObject
    abstract fun lane(): Int

    data class Ping(val sentAtMs: Long) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "ping")
            put("sent_at_ms", sentAtMs)
        }
    }

    data class Pong(val echoSentAtMs: Long, val responderNowMs: Long) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "pong")
            put("echo_sent_at_ms", echoSentAtMs)
            put("responder_now_ms", responderNowMs)
        }
    }

    data class ClipboardPush(val mime: String, val text: String) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "clipboard_push")
            put("mime", mime)
            put("text", text)
        }
    }

    data class AiDigest(
        val digestId: String,
        val character: String,
        val title: String,
        val summary: String,
        val items: List<AiDigestItem>,
        val generatedAtRfc3339: String,
        val unread: Boolean = true,
    ) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "ai_digest")
            put("digest_id", digestId)
            put("character", character)
            put("title", title)
            put("summary", summary)
            put("items", JSONArray().apply { items.forEach { put(it.toJson()) } })
            put("generated_at_rfc3339", generatedAtRfc3339)
            put("unread", unread)
        }
    }

    data class TransferOffer(
        val transferId: String,
        val fileName: String,
        val totalBytes: Long,
        val chunkSize: Int,
        val totalChunks: Int,
        val fileSha256Hex: String,
    ) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "transfer_offer")
            put("transfer_id", transferId)
            put("file_name", fileName)
            put("total_bytes", totalBytes)
            put("chunk_size", chunkSize)
            put("total_chunks", totalChunks)
            put("file_sha256_hex", fileSha256Hex)
        }
    }

    data class TransferAccept(val transferId: String, val completedChunks: List<Int>) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "transfer_accept")
            put("transfer_id", transferId)
            put("completed_chunks", JSONArray(completedChunks))
        }
    }

    data class TransferChunk(
        val transferId: String,
        val chunkIndex: Int,
        val chunkSha256Hex: String,
        val dataHex: String,
    ) : FireBondMessage() {
        override fun lane() = 2
        override fun toJson() = JSONObject().apply {
            put("type", "transfer_chunk")
            put("transfer_id", transferId)
            put("chunk_index", chunkIndex)
            put("chunk_sha256_hex", chunkSha256Hex)
            put("data_hex", dataHex)
        }
    }

    data class TransferAck(val transferId: String, val chunkIndex: Int) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "transfer_ack")
            put("transfer_id", transferId)
            put("chunk_index", chunkIndex)
        }
    }

    data class TransferComplete(
        val transferId: String,
        val savedPath: String,
        val verifiedSha256Hex: String,
    ) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "transfer_complete")
            put("transfer_id", transferId)
            put("saved_path", savedPath)
            put("verified_sha256_hex", verifiedSha256Hex)
        }
    }

    data class RawJson(val raw: JSONObject) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = raw
    }

    data class Error(val message: String) : FireBondMessage() {
        override fun lane() = 0
        override fun toJson() = JSONObject().apply {
            put("type", "error")
            put("message", message)
        }
    }

    companion object {
        fun fromJson(obj: JSONObject): FireBondMessage = when (obj.optString("type")) {
            "ping" -> Ping(obj.getLong("sent_at_ms"))
            "pong" -> Pong(obj.getLong("echo_sent_at_ms"), obj.getLong("responder_now_ms"))
            "clipboard_push" -> ClipboardPush(obj.optString("mime", "text/plain"), obj.getString("text"))
            "ai_digest" -> {
                val arr = obj.optJSONArray("items") ?: JSONArray()
                val items = (0 until arr.length()).map { AiDigestItem.fromJson(arr.getJSONObject(it)) }
                AiDigest(
                    digestId = obj.getString("digest_id"),
                    character = obj.optString("character", "Stolas"),
                    title = obj.getString("title"),
                    summary = obj.getString("summary"),
                    items = items,
                    generatedAtRfc3339 = obj.optString("generated_at_rfc3339", ""),
                    unread = obj.optBoolean("unread", true),
                )
            }
            "transfer_offer" -> TransferOffer(
                obj.getString("transfer_id"),
                obj.getString("file_name"),
                obj.getLong("total_bytes"),
                obj.getInt("chunk_size"),
                obj.getInt("total_chunks"),
                obj.getString("file_sha256_hex"),
            )
            "transfer_accept" -> {
                val arr = obj.optJSONArray("completed_chunks") ?: JSONArray()
                val list = (0 until arr.length()).map { arr.getInt(it) }
                TransferAccept(obj.getString("transfer_id"), list)
            }
            "transfer_chunk" -> TransferChunk(
                obj.getString("transfer_id"),
                obj.getInt("chunk_index"),
                obj.getString("chunk_sha256_hex"),
                obj.getString("data_hex"),
            )
            "transfer_ack" -> TransferAck(obj.getString("transfer_id"), obj.getInt("chunk_index"))
            "transfer_complete" -> TransferComplete(
                obj.getString("transfer_id"),
                obj.getString("saved_path"),
                obj.getString("verified_sha256_hex"),
            )
            "error" -> Error(obj.optString("message", "Unknown error"))
            else -> RawJson(obj)
        }
    }
}

class EncryptedChannel private constructor(
    private val socket: Socket,
    val peerId: String,
    val peerDisplayName: String,
    private val sendKey: ByteArray,
    private val recvKey: ByteArray,
    private val sendDir: ByteArray,
    private val recvDir: ByteArray,
) : AutoCloseable {
    private val input = DataInputStream(socket.getInputStream())
    private val output = DataOutputStream(socket.getOutputStream())
    private var sendSeq: Long = 0L
    private var recvSeq: Long = 0L

    private fun buildNonce(dir: ByteArray, seq: Long): ByteArray {
        val n = ByteArray(12)
        System.arraycopy(dir, 0, n, 0, 4)
        ByteBuffer.wrap(n, 4, 8).order(ByteOrder.BIG_ENDIAN).putLong(seq)
        return n
    }

    fun sendMessage(msg: FireBondMessage) {
        val payload = msg.toJson().toString().toByteArray(Charsets.UTF_8)
        require(payload.size <= MAX_FRAME_BYTES) { "Payload exceeds MAX_FRAME_BYTES" }

        val (compMode, wireBody) = if (payload.size >= 64) {
            val comp = FireBondCrypto.lzFastCompress(payload)
            if (comp.size * 100 < payload.size * 92) 1 to comp else 0 to payload
        } else {
            0 to payload
        }

        val seq = sendSeq++
        val nonce = buildNonce(sendDir, seq)
        val aad = ByteArray(11)
        aad[0] = 1
        aad[1] = msg.lane().toByte()
        aad[2] = compMode.toByte()
        ByteBuffer.wrap(aad, 3, 8).order(ByteOrder.BIG_ENDIAN).putLong(seq)

        val (ct, tag) = FireBondCrypto.chacha20Poly1305Seal(sendKey, nonce, aad, wireBody)
        val header = ByteArray(15)
        System.arraycopy(aad, 0, header, 0, 11)
        ByteBuffer.wrap(header, 11, 4).order(ByteOrder.BIG_ENDIAN).putInt(ct.size)

        output.write(header)
        output.write(ct)
        output.write(tag)
        output.flush()
    }

    fun recvMessage(): FireBondMessage {
        val header = ByteArray(15)
        input.readFully(header)
        require(header[0].toInt() == 1) { "Unsupported frame version ${header[0]}" }
        val compMode = header[2].toInt() and 0xff
        val seq = ByteBuffer.wrap(header, 3, 8).order(ByteOrder.BIG_ENDIAN).long
        require(seq == recvSeq) { "Replay/reorder detected: expected $recvSeq got $seq" }
        val ctLen = ByteBuffer.wrap(header, 11, 4).order(ByteOrder.BIG_ENDIAN).int
        require(ctLen in 0..(MAX_FRAME_BYTES + 64)) { "Ciphertext frame too large: $ctLen" }

        val ct = ByteArray(ctLen)
        input.readFully(ct)
        val tag = ByteArray(16)
        input.readFully(tag)

        val nonce = buildNonce(recvDir, seq)
        val plainWire = FireBondCrypto.chacha20Poly1305Open(
            recvKey,
            nonce,
            header.copyOfRange(0, 11),
            ct,
            tag,
        )
        recvSeq++

        val plain = when (compMode) {
            0 -> plainWire
            1 -> FireBondCrypto.lzFastDecompress(plainWire, MAX_FRAME_BYTES)
            else -> throw IllegalArgumentException("Unknown compression mode $compMode")
        }
        return FireBondMessage.fromJson(JSONObject(String(plain, Charsets.UTF_8)))
    }

    override fun close() {
        FireBondCrypto.zeroize(sendKey)
        FireBondCrypto.zeroize(recvKey)
        socket.close()
    }

    companion object {
        const val MAX_FRAME_BYTES = 4 * 1024 * 1024

        private fun writePlainMsg(out: DataOutputStream, bytes: ByteArray) {
            out.writeInt(bytes.size)
            out.write(bytes)
            out.flush()
        }

        private fun readPlainMsg(inp: DataInputStream): ByteArray {
            val len = inp.readInt()
            require(len in 1..(64 * 1024)) { "Invalid handshake frame length $len" }
            val buf = ByteArray(len)
            inp.readFully(buf)
            return buf
        }

        private fun computeClientHelloMac(
            pairRootKey: ByteArray,
            peerId: String,
            clientEphPub: ByteArray,
            clientNonce: ByteArray,
        ): ByteArray {
            val pre = "fb-c2s-hello-v1:$peerId".toByteArray(Charsets.UTF_8)
            val data = ByteArray(pre.size + 32 + 16)
            System.arraycopy(pre, 0, data, 0, pre.size)
            System.arraycopy(clientEphPub, 0, data, pre.size, 32)
            System.arraycopy(clientNonce, 0, data, pre.size + 32, 16)
            return FireBondCrypto.hmacSha256(pairRootKey, data)
        }

        private fun computeServerHelloMac(
            pairRootKey: ByteArray,
            serverId: String,
            srvEphPub: ByteArray,
            cliEphPub: ByteArray,
            cliNonce: ByteArray,
            srvNonce: ByteArray,
        ): ByteArray {
            val pre = "fb-s2c-hello-v1:$serverId".toByteArray(Charsets.UTF_8)
            val data = ByteArray(pre.size + 96)
            var off = 0
            System.arraycopy(pre, 0, data, off, pre.size); off += pre.size
            System.arraycopy(srvEphPub, 0, data, off, 32); off += 32
            System.arraycopy(cliEphPub, 0, data, off, 32); off += 32
            System.arraycopy(cliNonce, 0, data, off, 16); off += 16
            System.arraycopy(srvNonce, 0, data, off, 16)
            return FireBondCrypto.hmacSha256(pairRootKey, data)
        }

        private fun deriveSessionKeys(
            pairRootKey: ByteArray,
            dh: ByteArray,
            cliNonce: ByteArray,
            srvNonce: ByteArray,
        ): Pair<ByteArray, ByteArray> {
            val ikm = ByteArray(64)
            System.arraycopy(dh, 0, ikm, 0, 32)
            System.arraycopy(cliNonce, 0, ikm, 32, 16)
            System.arraycopy(srvNonce, 0, ikm, 48, 16)
            val prk = FireBondCrypto.hkdfExtract(pairRootKey, ikm)
            val c2s = FireBondCrypto.hkdfExpand(prk, "firebond-session-c2s-v1".toByteArray(Charsets.UTF_8), 32)
            val s2c = FireBondCrypto.hkdfExpand(prk, "firebond-session-s2c-v1".toByteArray(Charsets.UTF_8), 32)
            FireBondCrypto.zeroize(prk)
            return c2s to s2c
        }

        fun connectInitiator(
            host: String,
            port: Int,
            store: TrustStore,
            targetPeerId: String,
            timeoutMs: Int = 5000,
        ): EncryptedChannel {
            val peer = store.activePeer(targetPeerId)
                ?: throw IllegalStateException("Peer $targetPeerId is not paired or has been revoked")
            val pairKey = peer.pairRootKey()
            val sock = Socket()
            sock.connect(InetSocketAddress(host, port), timeoutMs)
            sock.soTimeout = 15000
            val out = DataOutputStream(sock.getOutputStream())
            val inp = DataInputStream(sock.getInputStream())

            val (ephSec, ephPub) = FireBondCrypto.x25519Keypair()
            val cliNonce = FireBondCrypto.randomBytes(16)
            val mac = computeClientHelloMac(pairKey, store.localDeviceId, ephPub, cliNonce)
            val hello = JSONObject().apply {
                put("version", 1)
                put("peer_id", store.localDeviceId)
                put("eph_pub_hex", FireBondCrypto.hexEncode(ephPub))
                put("client_nonce_hex", FireBondCrypto.hexEncode(cliNonce))
                put("auth_tag_hex", FireBondCrypto.hexEncode(mac))
            }
            writePlainMsg(out, hello.toString().toByteArray(Charsets.UTF_8))

            val resp = JSONObject(String(readPlainMsg(inp), Charsets.UTF_8))
            require(resp.getInt("version") == 1 && resp.getString("peer_id") == peer.peerId) {
                "ServerHello peer identity mismatch"
            }
            val srvEphPub = FireBondCrypto.hexDecode(resp.getString("eph_pub_hex"))
            val srvNonce = FireBondCrypto.hexDecode(resp.getString("server_nonce_hex"))
            val srvTag = FireBondCrypto.hexDecode(resp.getString("auth_tag_hex"))
            val expectedSrvMac = computeServerHelloMac(
                pairKey, resp.getString("peer_id"), srvEphPub, ephPub, cliNonce, srvNonce
            )
            require(FireBondCrypto.ctEq(expectedSrvMac, srvTag)) {
                "Mutual authentication failed: invalid ServerHello MAC"
            }
            val dh = FireBondCrypto.x25519DiffieHellman(ephSec, srvEphPub)
            val (c2s, s2c) = deriveSessionKeys(pairKey, dh, cliNonce, srvNonce)
            FireBondCrypto.zeroize(dh)
            FireBondCrypto.zeroize(ephSec)
            FireBondCrypto.zeroize(pairKey)

            return EncryptedChannel(
                socket = sock,
                peerId = peer.peerId,
                peerDisplayName = peer.displayName,
                sendKey = c2s,
                recvKey = s2c,
                sendDir = "FBC2".toByteArray(Charsets.US_ASCII),
                recvDir = "FBS2".toByteArray(Charsets.US_ASCII),
            )
        }

        fun sendStreamResumable(
            chan: EncryptedChannel,
            fileName: String,
            totalBytes: Long,
            streamSupplier: () -> InputStream,
            chunkSize: Int = 256 * 1024,
            onProgress: (Int, Int, Long, Long) -> Unit = { _, _, _, _ -> },
        ): String {
            // 1. Compute full-file SHA-256 first
            val md = java.security.MessageDigest.getInstance("SHA-256")
            streamSupplier().use { inp ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = inp.read(buf)
                    if (n <= 0) break
                    md.update(buf, 0, n)
                }
            }
            val fullHex = FireBondCrypto.hexEncode(md.digest())
            val totalChunks = if (totalBytes == 0L) 0 else ((totalBytes + chunkSize - 1) / chunkSize).toInt()
            val txId = "tx-${fullHex.substring(0, 16)}"

            chan.sendMessage(
                FireBondMessage.TransferOffer(
                    transferId = txId,
                    fileName = fileName,
                    totalBytes = totalBytes,
                    chunkSize = chunkSize,
                    totalChunks = totalChunks,
                    fileSha256Hex = fullHex,
                )
            )
            val completedSet = when (val r = chan.recvMessage()) {
                is FireBondMessage.TransferAccept -> r.completedChunks.toSet()
                is FireBondMessage.Error -> throw IllegalStateException(r.message)
                else -> throw IllegalStateException("Unexpected reply to TransferOffer")
            }

            var sentBytes = (completedSet.size.toLong() * chunkSize.toLong()).coerceAtMost(totalBytes)
            var doneChunks = completedSet.size
            onProgress(doneChunks, totalChunks, sentBytes, totalBytes)

            streamSupplier().use { inp ->
                val buf = ByteArray(chunkSize)
                for (idx in 0 until totalChunks) {
                    val toRead = minOf(chunkSize.toLong(), totalBytes - idx.toLong() * chunkSize.toLong()).toInt()
                    var readOff = 0
                    while (readOff < toRead) {
                        val n = inp.read(buf, readOff, toRead - readOff)
                        if (n <= 0) break
                        readOff += n
                    }
                    if (completedSet.contains(idx)) continue
                    val slice = buf.copyOfRange(0, readOff)
                    val cHash = FireBondCrypto.hexEncode(FireBondCrypto.sha256(slice))
                    chan.sendMessage(
                        FireBondMessage.TransferChunk(
                            transferId = txId,
                            chunkIndex = idx,
                            chunkSha256Hex = cHash,
                            dataHex = FireBondCrypto.hexEncode(slice),
                        )
                    )
                    when (val ack = chan.recvMessage()) {
                        is FireBondMessage.TransferAck -> {
                            doneChunks++
                            sentBytes = (sentBytes + readOff).coerceAtMost(totalBytes)
                            onProgress(doneChunks, totalChunks, sentBytes, totalBytes)
                        }
                        is FireBondMessage.Error -> throw IllegalStateException(ack.message)
                        else -> throw IllegalStateException("Unexpected chunk ACK")
                    }
                }
            }
            return when (val comp = chan.recvMessage()) {
                is FireBondMessage.TransferComplete -> comp.savedPath
                is FireBondMessage.Error -> throw IllegalStateException(comp.message)
                else -> throw IllegalStateException("Unexpected completion frame")
            }
        }
    }
}

package tr.com.blazeos.firebond.protocol

import org.json.JSONArray
import org.json.JSONObject
import tr.com.blazeos.firebond.crypto.FireBondCrypto
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URL

data class RelayEnvelope(
    val version: Int = 1,
    val mailboxId: String,
    val envelopeId: String,
    val senderTag: String,
    val nonceHex: String,
    val ciphertextHex: String,
    val tagHex: String,
    val createdAtMs: Long,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("version", version)
        put("mailbox_id", mailboxId)
        put("envelope_id", envelopeId)
        put("sender_tag", senderTag)
        put("nonce_hex", nonceHex)
        put("ciphertext_hex", ciphertextHex)
        put("tag_hex", tagHex)
        put("created_at_ms", createdAtMs)
    }

    companion object {
        fun fromJson(obj: JSONObject): RelayEnvelope = RelayEnvelope(
            version = obj.getInt("version"),
            mailboxId = obj.getString("mailbox_id"),
            envelopeId = obj.getString("envelope_id"),
            senderTag = obj.getString("sender_tag"),
            nonceHex = obj.getString("nonce_hex"),
            ciphertextHex = obj.getString("ciphertext_hex"),
            tagHex = obj.getString("tag_hex"),
            createdAtMs = obj.optLong("created_at_ms", 0L),
        )
    }
}

object RelayClient {
    fun validateRelayUrl(raw: String): String {
        val trimmed = raw.trim().trimEnd('/')
        require(trimmed.isNotEmpty()) { "Relay URL cannot be empty" }
        require(!trimmed.any { it.isISOControl() || it.isWhitespace() }) { "Relay URL has invalid whitespace" }
        require(!trimmed.contains('?') && !trimmed.contains('#')) { "Relay base URL must not contain query/fragment" }
        val url = URL(trimmed)
        require(!url.userInfo.orEmpty().isNotEmpty()) { "Embedded credentials forbidden in Relay URL" }
        val host = url.host.lowercase()
        val isLoopback = host == "127.0.0.1" || host == "localhost" || host == "10.0.2.2" || host == "::1"
        require(url.protocol == "https" || (url.protocol == "http" && isLoopback)) {
            "Cleartext http:// relay rejected outside localhost/10.0.2.2"
        }
        return trimmed
    }

    fun sealEnvelope(
        pairRootKey: ByteArray,
        senderDeviceId: String,
        recipientPeerId: String,
        msg: FireBondMessage,
        fixedNonce: ByteArray? = null,
        fixedEnvelopeId: String? = null,
        fixedCreatedMs: Long? = null,
    ): RelayEnvelope {
        val (mailboxId, _) = FireBondCrypto.deriveRelayMailbox(pairRootKey, recipientPeerId)
        val senderTag = FireBondCrypto.deriveSenderTag(pairRootKey, senderDeviceId)
        val envKey = FireBondCrypto.deriveRelayAeadKey(pairRootKey, mailboxId)
        val nonce = fixedNonce ?: FireBondCrypto.randomBytes(12)
        val envelopeId = fixedEnvelopeId ?: ("fb-env-" + FireBondCrypto.hexEncode(FireBondCrypto.randomBytes(12)))
        val createdMs = fixedCreatedMs ?: System.currentTimeMillis()
        val aad = FireBondCrypto.relayEnvelopeAad(mailboxId, senderTag, envelopeId)
        val pt = msg.toJson().toString().toByteArray(Charsets.UTF_8)
        val (ct, tag) = FireBondCrypto.chacha20Poly1305Seal(envKey, nonce, aad, pt)
        FireBondCrypto.zeroize(envKey)
        return RelayEnvelope(
            version = 1,
            mailboxId = mailboxId,
            envelopeId = envelopeId,
            senderTag = senderTag,
            nonceHex = FireBondCrypto.hexEncode(nonce),
            ciphertextHex = FireBondCrypto.hexEncode(ct),
            tagHex = FireBondCrypto.hexEncode(tag),
            createdAtMs = createdMs,
        )
    }

    fun openEnvelope(
        pairRootKey: ByteArray,
        localDeviceId: String,
        env: RelayEnvelope,
    ): FireBondMessage {
        require(env.version == 1) { "Unsupported RelayEnvelope version ${env.version}" }
        val (expectedMailbox, _) = FireBondCrypto.deriveRelayMailbox(pairRootKey, localDeviceId)
        require(
            FireBondCrypto.ctEq(
                expectedMailbox.toByteArray(Charsets.UTF_8),
                env.mailboxId.lowercase().toByteArray(Charsets.UTF_8),
            )
        ) { "RelayEnvelope mailbox_id mismatch for local device" }

        val nonce = FireBondCrypto.hexDecode(env.nonceHex)
        val tag = FireBondCrypto.hexDecode(env.tagHex)
        val ct = FireBondCrypto.hexDecode(env.ciphertextHex)
        val aad = FireBondCrypto.relayEnvelopeAad(env.mailboxId, env.senderTag, env.envelopeId)
        val envKey = FireBondCrypto.deriveRelayAeadKey(pairRootKey, env.mailboxId)
        val pt = try {
            FireBondCrypto.chacha20Poly1305Open(envKey, nonce, aad, ct, tag)
        } finally {
            FireBondCrypto.zeroize(envKey)
        }
        return FireBondMessage.fromJson(JSONObject(String(pt, Charsets.UTF_8)))
    }

    private const val MAX_RESPONSE_BYTES = 2 * 1024 * 1024 // 2 MiB hard cap (3x 560 KB page fits cleanly)
    private const val POLL_PAGE_LIMIT = 3
    private const val MAX_POLL_PAGES = 40

    private fun httpRequest(
        method: String,
        fullUrl: String,
        bearerSecret: String? = null,
        jsonBody: String? = null,
    ): Pair<Int, String> {
        val conn = (URL(fullUrl).openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = 10_000
            readTimeout = 15_000
            useCaches = false
            if (bearerSecret != null) {
                setRequestProperty("Authorization", "Bearer ${bearerSecret.trim()}")
            }
            if (jsonBody != null) {
                doOutput = true
                setRequestProperty("Content-Type", "application/json")
            }
        }
        try {
            if (jsonBody != null) {
                conn.outputStream.use { it.write(jsonBody.toByteArray(Charsets.UTF_8)) }
            }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val out = ByteArrayOutputStream()
            stream?.use { inp ->
                val buf = ByteArray(8192)
                var total = 0
                while (true) {
                    val remaining = MAX_RESPONSE_BYTES - total
                    if (remaining <= 0) {
                        if (inp.read() != -1) {
                            throw IOException("Relay response exceeded maximum size ($MAX_RESPONSE_BYTES bytes)")
                        }
                        break
                    }
                    val toRead = minOf(buf.size, remaining)
                    val n = inp.read(buf, 0, toRead)
                    if (n <= 0) break
                    out.write(buf, 0, n)
                    total += n
                }
            }
            return code to out.toString(Charsets.UTF_8.name())
        } finally {
            conn.disconnect()
        }
    }

    fun healthCheck(baseUrl: String): String {
        val base = validateRelayUrl(baseUrl)
        val (code, body) = httpRequest("GET", "$base/health")
        require(code in 200..299) { "Relay health HTTP $code: $body" }
        return body
    }

    fun enqueueEnvelope(baseUrl: String, mailboxId: String, mailboxSecret: String, env: RelayEnvelope) {
        val base = validateRelayUrl(baseUrl)
        val (code, body) = httpRequest(
            "POST",
            "$base/v1/mailbox/$mailboxId/enqueue",
            bearerSecret = mailboxSecret,
            jsonBody = env.toJson().toString(),
        )
        require(code in 200..299) { "Relay enqueue HTTP $code: $body" }
    }

    fun pollAndOpenAll(
        store: TrustStore,
        relayUrl: String,
    ): List<Triple<String, String, FireBondMessage>> {
        val base = validateRelayUrl(relayUrl)
        val out = mutableListOf<Triple<String, String, FireBondMessage>>()
        for (peer in store.peers.values) {
            if (peer.revoked) continue
            val pairKey = peer.pairRootKey()
            try {
                val (mailboxId, secret) = FireBondCrypto.deriveRelayMailbox(pairKey, store.localDeviceId)
                for (page in 0 until MAX_POLL_PAGES) {
                    val (code, body) = httpRequest(
                        "GET",
                        "$base/v1/mailbox/$mailboxId/poll?limit=$POLL_PAGE_LIMIT",
                        bearerSecret = secret,
                    )
                    if (code !in 200..299) break
                    val arr = runCatching { JSONObject(body).optJSONArray("envelopes") }
                        .getOrNull() ?: break
                    if (arr.length() == 0) break
                    val ackIds = mutableListOf<String>()
                    for (i in 0 until arr.length()) {
                        val env = runCatching { RelayEnvelope.fromJson(arr.getJSONObject(i)) }
                            .getOrNull() ?: continue
                        ackIds.add(env.envelopeId)
                        runCatching { openEnvelope(pairKey, store.localDeviceId, env) }
                            .onSuccess { msg -> out.add(Triple(peer.peerId, peer.displayName, msg)) }
                    }
                    if (ackIds.isNotEmpty()) {
                        val ackPayload = JSONObject().put("envelope_ids", JSONArray(ackIds)).toString()
                        val (ackCode, _) = httpRequest(
                            "POST",
                            "$base/v1/mailbox/$mailboxId/ack",
                            bearerSecret = secret,
                            jsonBody = ackPayload,
                        )
                        if (ackCode !in 200..299) break
                    } else {
                        break
                    }
                    if (arr.length() < POLL_PAGE_LIMIT) break
                }
            } finally {
                FireBondCrypto.zeroize(pairKey)
            }
        }
        return out
    }

    fun pushMessageToPeer(
        store: TrustStore,
        peer: PairedPeer,
        msg: FireBondMessage,
        globalRelayUrl: String,
        preferTailscale: Boolean,
    ): String {
        val candidates = mutableListOf<Pair<String, String>>()
        if (peer.lastEndpoint.isNotBlank()) candidates.add("Wi-Fi LAN" to peer.lastEndpoint)
        if (preferTailscale && peer.tailscaleEndpoint.isNotBlank()) {
            candidates.add("Tailscale P2P" to peer.tailscaleEndpoint)
        }
        for ((label, ep) in candidates) {
            val parts = ep.split(':')
            val host = parts[0]
            val port = parts.getOrNull(1)?.toIntOrNull() ?: 47890
            val res = runCatching {
                EncryptedChannel.connectInitiator(host, port, store, peer.peerId, 3500).use { ch ->
                    ch.sendMessage(msg)
                }
            }
            if (res.isSuccess) return "$label ($ep)"
        }
        val relayCandidate = peer.relayUrl.ifBlank { globalRelayUrl }
        if (relayCandidate.isNotBlank()) {
            val base = validateRelayUrl(relayCandidate)
            val pairKey = peer.pairRootKey()
            try {
                val (mbId, mbSec) = FireBondCrypto.deriveRelayMailbox(pairKey, peer.peerId)
                val env = sealEnvelope(pairKey, store.localDeviceId, peer.peerId, msg)
                enqueueEnvelope(base, mbId, mbSec, env)
                return "Zero-Knowledge Relay"
            } finally {
                FireBondCrypto.zeroize(pairKey)
            }
        }
        throw IllegalStateException("No reachable LAN, Tailscale, or Relay route for ${peer.displayName}")
    }
}

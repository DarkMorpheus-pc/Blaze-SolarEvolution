package tr.com.blazeos.firebond.protocol

import org.json.JSONArray
import org.json.JSONObject
import tr.com.blazeos.firebond.crypto.FireBondCrypto
import java.io.File
import java.time.Instant

data class PairingOffer(
    val version: Int = 1,
    val deviceId: String,
    val displayName: String,
    val staticPubHex: String,
    val pairingTokenHex: String,
    val addrHint: String = "",
) {
    fun toUri(): String =
        "firebond://pair?v=$version&id=$deviceId&name=${displayName.replace("&", "_").replace(" ", "%20")}&pub=$staticPubHex&tok=$pairingTokenHex&addr=$addrHint"

    fun toReplyUri(): String =
        "firebond://pair-reply?v=$version&id=$deviceId&name=${displayName.replace("&", "_").replace(" ", "%20")}&pub=$staticPubHex&tok=$pairingTokenHex&addr=$addrHint"

    companion object {
        fun fromUri(uri: String): PairingOffer {
            val trimmed = uri.trim()
            val rest = when {
                trimmed.startsWith("firebond://pair?") -> trimmed.removePrefix("firebond://pair?")
                trimmed.startsWith("firebond://pair-reply?") -> trimmed.removePrefix("firebond://pair-reply?")
                else -> throw IllegalArgumentException("Invalid FireBond pairing URI prefix")
            }
            val kv = mutableMapOf<String, String>()
            for (pair in rest.split('&')) {
                val idx = pair.indexOf('=')
                if (idx > 0) {
                    val k = pair.substring(0, idx)
                    val v = pair.substring(idx + 1).replace("%20", " ")
                    kv[k] = v
                }
            }
            val ver = kv["v"]?.toIntOrNull() ?: throw IllegalArgumentException("Missing pairing URI version")
            require(ver == 1) { "Unsupported FireBond pairing version $ver" }
            return PairingOffer(
                version = ver,
                deviceId = kv["id"] ?: throw IllegalArgumentException("Missing id"),
                displayName = kv["name"] ?: "Paired Device",
                staticPubHex = kv["pub"] ?: throw IllegalArgumentException("Missing pub"),
                pairingTokenHex = kv["tok"] ?: throw IllegalArgumentException("Missing tok"),
                addrHint = kv["addr"] ?: "",
            )
        }
    }
}

data class PairedPeer(
    val peerId: String,
    val displayName: String,
    val staticPubHex: String,
    val pairRootKeyHex: String,
    val pairedAt: String,
    val revoked: Boolean = false,
    val lastEndpoint: String = "",
    val tailscaleEndpoint: String = "",
    val relayUrl: String = "",
) {
    fun pairRootKey(): ByteArray = FireBondCrypto.hexDecode(pairRootKeyHex)

    fun toJson(): JSONObject = JSONObject().apply {
        put("peer_id", peerId)
        put("display_name", displayName)
        put("static_pub_hex", staticPubHex)
        put("pair_root_key_hex", pairRootKeyHex)
        put("paired_at", pairedAt)
        put("revoked", revoked)
        put("last_endpoint", lastEndpoint)
        put("tailscale_endpoint", tailscaleEndpoint)
        put("relay_url", relayUrl)
    }

    companion object {
        fun fromJson(obj: JSONObject): PairedPeer = PairedPeer(
            peerId = obj.getString("peer_id"),
            displayName = obj.getString("display_name"),
            staticPubHex = obj.getString("static_pub_hex"),
            pairRootKeyHex = obj.getString("pair_root_key_hex"),
            pairedAt = obj.optString("paired_at", ""),
            revoked = obj.optBoolean("revoked", false),
            lastEndpoint = obj.optString("last_endpoint", ""),
            tailscaleEndpoint = obj.optString("tailscale_endpoint", ""),
            relayUrl = obj.optString("relay_url", ""),
        )
    }
}

class TrustStore private constructor(
    val localDeviceId: String,
    var localDisplayName: String,
    val localStaticSecHex: String,
    val localStaticPubHex: String,
    val peers: MutableMap<String, PairedPeer>,
    val pendingOffers: MutableMap<String, String>,
) {
    fun localStaticSecret(): ByteArray = FireBondCrypto.hexDecode(localStaticSecHex)
    fun localStaticPub(): ByteArray = FireBondCrypto.hexDecode(localStaticPubHex)

    fun activePeer(peerId: String): PairedPeer? = peers[peerId]?.takeIf { !it.revoked }

    fun revokePeer(peerId: String): Boolean {
        val p = peers[peerId] ?: return false
        peers[peerId] = p.copy(revoked = true)
        return true
    }

    fun updateEndpoints(peerId: String, lanEndpoint: String, tailscaleEndpoint: String, relayUrl: String) {
        val p = peers[peerId] ?: return
        peers[peerId] = p.copy(
            lastEndpoint = lanEndpoint.trim(),
            tailscaleEndpoint = tailscaleEndpoint.trim(),
            relayUrl = relayUrl.trim(),
        )
    }

    fun saveAt(file: File) {
        file.parentFile?.mkdirs()
        val obj = JSONObject().apply {
            put("schema_version", 1)
            put("local_device_id", localDeviceId)
            put("local_display_name", localDisplayName)
            put("local_static_sec_hex", localStaticSecHex)
            put("local_static_pub_hex", localStaticPubHex)
            put("peers", JSONObject().apply {
                for ((k, v) in peers) put(k, v.toJson())
            })
            put("pending_offers", JSONObject().apply {
                for ((k, v) in pendingOffers) put(k, v)
            })
        }
        val tmp = File(file.parentFile, "${file.name}.tmp.${System.nanoTime()}")
        tmp.writeText(obj.toString(2), Charsets.UTF_8)
        tmp.setReadable(true, true)
        tmp.setWritable(true, true)
        if (!tmp.renameTo(file)) {
            file.writeText(obj.toString(2), Charsets.UTF_8)
            tmp.delete()
        }
    }

    fun createPairingOffer(addrHint: String = ""): PairingOffer {
        val tokHex = FireBondCrypto.hexEncode(FireBondCrypto.randomBytes(16))
        while (pendingOffers.size >= 16) {
            val oldest = pendingOffers.entries.minByOrNull { it.value }?.key ?: break
            pendingOffers.remove(oldest)
        }
        pendingOffers[tokHex] = Instant.now().toString()
        return PairingOffer(
            version = 1,
            deviceId = localDeviceId,
            displayName = localDisplayName,
            staticPubHex = localStaticPubHex,
            pairingTokenHex = tokHex,
            addrHint = addrHint,
        )
    }

    fun completePairing(offer: PairingOffer): Pair<PairedPeer, String> {
        require(offer.deviceId != localDeviceId) { "Refused self-pairing with local device_id" }
        val localSec = localStaticSecret()
        val localPub = localStaticPub()
        val peerPub = FireBondCrypto.hexDecode(offer.staticPubHex)
        require(peerPub.size == 32) { "Invalid peer static public key" }
        val token = FireBondCrypto.hexDecode(offer.pairingTokenHex)
        require(token.size >= 16) { "Pairing token too short" }

        val dh = FireBondCrypto.x25519DiffieHellman(localSec, peerPub)
        FireBondCrypto.zeroize(localSec)

        val loFirst = compareUnsigned(localPub, peerPub) <= 0
        val pubA = if (loFirst) localPub else peerPub
        val pubB = if (loFirst) peerPub else localPub
        val transcript = ByteArray(64 + token.size)
        System.arraycopy(pubA, 0, transcript, 0, 32)
        System.arraycopy(pubB, 0, transcript, 32, 32)
        System.arraycopy(token, 0, transcript, 64, token.size)

        val prk = FireBondCrypto.hkdfExtract(token, dh)
        FireBondCrypto.zeroize(dh)
        val pairRootKey = FireBondCrypto.hkdfExpand(
            prk,
            "firebond-pair-root-v1".toByteArray(Charsets.UTF_8),
            32,
        )
        FireBondCrypto.zeroize(prk)
        val sas = FireBondCrypto.deriveSasCode(pairRootKey, transcript)
        val peer = PairedPeer(
            peerId = offer.deviceId,
            displayName = offer.displayName,
            staticPubHex = offer.staticPubHex,
            pairRootKeyHex = FireBondCrypto.hexEncode(pairRootKey),
            pairedAt = Instant.now().toString(),
            revoked = false,
            lastEndpoint = offer.addrHint.trim(),
        )
        FireBondCrypto.zeroize(pairRootKey)
        peers[peer.peerId] = peer
        return peer to sas
    }

    fun acceptPairingOffer(offer: PairingOffer, localAddrHint: String = ""): Triple<PairedPeer, String, PairingOffer> {
        val (peer, sas) = completePairing(offer)
        val reply = PairingOffer(
            version = 1,
            deviceId = localDeviceId,
            displayName = localDisplayName,
            staticPubHex = localStaticPubHex,
            pairingTokenHex = offer.pairingTokenHex,
            addrHint = localAddrHint,
        )
        return Triple(peer, sas, reply)
    }

    fun finalizePairingReply(reply: PairingOffer): Pair<PairedPeer, String> {
        require(pendingOffers.remove(reply.pairingTokenHex) != null) {
            "Rejected pair-reply: unknown or already-consumed one-time pairing token"
        }
        return completePairing(reply)
    }

    companion object {
        private fun compareUnsigned(a: ByteArray, b: ByteArray): Int {
            for (i in 0 until minOf(a.size, b.size)) {
                val ai = a[i].toInt() and 0xff
                val bi = b[i].toInt() and 0xff
                if (ai != bi) return ai - bi
            }
            return a.size - b.size
        }

        fun loadOrCreateAt(file: File, defaultName: String): TrustStore {
            if (file.isFile) {
                val obj = JSONObject(file.readText(Charsets.UTF_8))
                val peersMap = mutableMapOf<String, PairedPeer>()
                val pj = obj.optJSONObject("peers")
                if (pj != null) {
                    for (k in pj.keys()) {
                        peersMap[k] = PairedPeer.fromJson(pj.getJSONObject(k))
                    }
                }
                val offersMap = mutableMapOf<String, String>()
                val oj = obj.optJSONObject("pending_offers")
                if (oj != null) {
                    for (k in oj.keys()) {
                        offersMap[k] = oj.getString(k)
                    }
                }
                return TrustStore(
                    localDeviceId = obj.getString("local_device_id"),
                    localDisplayName = obj.optString("local_display_name", defaultName),
                    localStaticSecHex = obj.getString("local_static_sec_hex"),
                    localStaticPubHex = obj.getString("local_static_pub_hex"),
                    peers = peersMap,
                    pendingOffers = offersMap,
                )
            }
            val (sec, pub) = FireBondCrypto.x25519Keypair()
            val idHex = FireBondCrypto.hexEncode(FireBondCrypto.randomBytes(8))
            return TrustStore(
                localDeviceId = "fb-$idHex",
                localDisplayName = defaultName,
                localStaticSecHex = FireBondCrypto.hexEncode(sec),
                localStaticPubHex = FireBondCrypto.hexEncode(pub),
                peers = mutableMapOf(),
                pendingOffers = mutableMapOf(),
            ).also { it.saveAt(file) }
        }
    }
}

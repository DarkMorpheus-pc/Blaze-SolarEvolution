package tr.com.blazeos.firebond.ui

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tr.com.blazeos.firebond.protocol.EncryptedChannel
import tr.com.blazeos.firebond.protocol.FireBondMessage
import tr.com.blazeos.firebond.protocol.PairingOffer
import tr.com.blazeos.firebond.protocol.RelayClient
import tr.com.blazeos.firebond.protocol.TrustStore
import java.io.File

private enum class FireBondTab(val label: String) {
    Devices("Cihazlar"),
    Transfer("Aktarım"),
    Digests("Raporlar"),
    Relay("Relay"),
}

@Composable
fun BlazeGlassCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(20.dp))
            .background(BlazeGlassColors.ElevatedGlass)
            .border(1.dp, BlazeGlassColors.BorderHairline, RoundedCornerShape(20.dp))
            .padding(16.dp)
    ) {
        content()
    }
}

@Composable
fun SolarFlareGauge(progress: Float, active: Boolean, modifier: Modifier = Modifier) {
    val inf = rememberInfiniteTransition(label = "flare")
    val spin by inf.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(tween(2400, easing = LinearEasing), RepeatMode.Restart),
        label = "spin",
    )
    Box(contentAlignment = Alignment.Center, modifier = modifier.size(112.dp)) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            drawArc(
                color = BlazeGlassColors.SolarAmber.copy(alpha = 0.18f),
                startAngle = 0f,
                sweepAngle = 360f,
                useCenter = false,
                style = Stroke(width = 14f, cap = StrokeCap.Round),
            )
            val sweep = when {
                progress > 0.001f -> progress.coerceIn(0f, 1f) * 360f
                active -> 110f
                else -> 45f
            }
            drawArc(
                brush = Brush.sweepGradient(
                    listOf(BlazeGlassColors.SolarAmber, BlazeGlassColors.AuroraCyan, BlazeGlassColors.RoseFlare)
                ),
                startAngle = -90f + if (active) spin else 0f,
                sweepAngle = sweep,
                useCenter = false,
                style = Stroke(width = 14f, cap = StrokeCap.Round),
            )
        }
        Text(
            text = if (progress > 0.001f) "${(progress * 100).toInt()}%" else "AEAD",
            color = BlazeGlassColors.TextPrimary,
            fontWeight = FontWeight.Bold,
            fontSize = 15.sp,
        )
    }
}

private fun postDigestNotification(ctx: Context, title: String, summary: String) {
    val nm = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
    val channelId = "firebond_digest"
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        nm.createNotificationChannel(
            NotificationChannel(channelId, "Blaze AI Motion Raporlar", NotificationManager.IMPORTANCE_DEFAULT)
        )
    }
    val notif = NotificationCompat.Builder(ctx, channelId)
        .setSmallIcon(android.R.drawable.ic_dialog_info)
        .setContentTitle(title)
        .setContentText(summary)
        .setStyle(NotificationCompat.BigTextStyle().bigText(summary))
        .setAutoCancel(true)
        .build()
    nm.notify((System.currentTimeMillis() and 0xffff).toInt(), notif)
}

private fun queryDisplayName(ctx: Context, uri: Uri): Pair<String, Long> {
    var name = "firebond-file"
    var size = 0L
    ctx.contentResolver.query(uri, null, null, null, null)?.use { c ->
        val nIdx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        val sIdx = c.getColumnIndex(OpenableColumns.SIZE)
        if (c.moveToFirst()) {
            if (nIdx >= 0) name = c.getString(nIdx) ?: name
            if (sIdx >= 0) size = c.getLong(sIdx)
        }
    }
    return name to size
}

@Composable
fun FireBondApp(initialDeepLinkUri: String?) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val prefs = remember { ctx.getSharedPreferences("firebond_prefs", Context.MODE_PRIVATE) }
    val storeFile = remember { File(File(ctx.filesDir, "firebond"), "peers.json") }
    var storeVersion by remember { mutableIntStateOf(0) }
    val store = remember(storeVersion) { TrustStore.loadOrCreateAt(storeFile, Build.MODEL ?: "Android") }

    var selectedTab by remember { mutableStateOf(FireBondTab.Devices) }
    var pairingInput by remember { mutableStateOf(initialDeepLinkUri ?: "") }
    var generatedUri by remember { mutableStateOf("") }
    var sasCode by remember { mutableStateOf("------") }
    var statusText by remember { mutableStateOf("X25519 + ChaCha20-Poly1305 Hazır") }

    var relayUrl by remember { mutableStateOf(prefs.getString("relay_url", "") ?: "") }
    var preferTailscale by remember { mutableStateOf(prefs.getBoolean("prefer_tailscale", true)) }
    var relayStatus by remember { mutableStateOf("") }

    var selectedPeerIdx by remember { mutableIntStateOf(0) }
    var transferProgress by remember { mutableFloatStateOf(0f) }
    var transferActive by remember { mutableStateOf(false) }
    var transferStatus by remember { mutableStateOf("Kesintiden devam eden AEAD aktarımı") }
    var clipText by remember { mutableStateOf("") }

    var digests by remember { mutableStateOf(listOf<FireBondMessage.AiDigest>()) }
    var digestStatus by remember { mutableStateOf("") }

    val activePeers = remember(storeVersion) { store.peers.values.filter { !it.revoked } }

    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        val peer = activePeers.getOrNull(selectedPeerIdx)
        if (peer == null) {
            transferStatus = "Önce eşleşmiş bir BlazeOS PC seçin."
            return@rememberLauncherForActivityResult
        }
        val endpoints = listOf(peer.lastEndpoint, peer.tailscaleEndpoint)
            .map { it.trim() }
            .filter { it.isNotBlank() }
            .distinct()
        if (endpoints.isEmpty()) {
            transferStatus = "Dosya aktarımı için cihazda LAN/Tailscale IP:47890 adresi olmalı."
            return@rememberLauncherForActivityResult
        }
        val (fname, fsize) = queryDisplayName(ctx, uri)
        transferActive = true
        transferProgress = 0.02f
        transferStatus = "$fname -> ${endpoints.first()}"

        scope.launch(Dispatchers.IO) {
            var lastErr: Throwable? = null
            var savedName: String? = null
            for (ep in endpoints) {
                val parts = ep.split(':')
                val host = parts[0]
                val port = parts.getOrNull(1)?.toIntOrNull() ?: 47890
                val attempt = runCatching {
                    EncryptedChannel.connectInitiator(host, port, store, peer.peerId).use { ch ->
                        EncryptedChannel.sendStreamResumable(
                            chan = ch,
                            fileName = fname,
                            totalBytes = fsize,
                            streamSupplier = {
                                ctx.contentResolver.openInputStream(uri)
                                    ?: throw IllegalStateException("Dosya açılamadı")
                            },
                        ) { done, tot, sent, tb ->
                            val pct = if (tb > 0) sent.toFloat() / tb.toFloat() else 1f
                            scope.launch(Dispatchers.Main) {
                                transferProgress = pct
                                transferStatus = "Parça $done/$tot (${(pct * 100).toInt()}%)"
                            }
                        }
                    }
                }
                if (attempt.isSuccess) {
                    savedName = attempt.getOrNull()
                    break
                } else {
                    lastErr = attempt.exceptionOrNull()
                }
            }
            val res = if (savedName != null) Result.success(savedName) else Result.failure(lastErr ?: IllegalStateException("Aktarım başarısız"))
            withContext(Dispatchers.Main) {
                transferActive = false
                res.onSuccess { saved ->
                    transferProgress = 1f
                    transferStatus = "Tamamlandı: $saved"
                }.onFailure { err ->
                    transferStatus = "Hata: ${err.message}"
                }
            }
        }
    }

    Scaffold(
        containerColor = BlazeGlassColors.CanvasBg,
        bottomBar = {
            NavigationBar(containerColor = BlazeGlassColors.SurfaceGlass) {
                FireBondTab.entries.forEach { tab ->
                    NavigationBarItem(
                        selected = selectedTab == tab,
                        onClick = { selectedTab = tab },
                        icon = {},
                        label = { Text(tab.label, fontWeight = FontWeight.SemiBold) },
                    )
                }
            }
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = "Blaze FireBond",
                color = BlazeGlassColors.TextPrimary,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                text = "Kimlik: ${store.localDeviceId}",
                color = BlazeGlassColors.TextSecondary,
                fontSize = 12.sp,
            )

            when (selectedTab) {
                FireBondTab.Devices -> {
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        item {
                            BlazeGlassCard {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Text("QR & 6 Haneli SAS Eşleştirme", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                                    OutlinedTextField(
                                        value = pairingInput,
                                        onValueChange = { pairingInput = it },
                                        label = { Text("firebond://pair?... veya pair-reply?...") },
                                        modifier = Modifier.fillMaxWidth(),
                                        singleLine = true,
                                    )
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        Button(
                                            colors = ButtonDefaults.buttonColors(containerColor = BlazeGlassColors.SolarAmber),
                                            onClick = {
                                                runCatching {
                                                    val offer = PairingOffer.fromUri(pairingInput)
                                                    val (peer, sas, reply) = store.acceptPairingOffer(offer)
                                                    store.saveAt(storeFile)
                                                    storeVersion++
                                                    sasCode = sas
                                                    generatedUri = reply.toReplyUri()
                                                    statusText = "Kabul edildi: ${peer.displayName}. Yanıt QR'ını PC'den taratın."
                                                }.onFailure { statusText = "Hata: ${it.message}" }
                                            },
                                        ) { Text("Teklifi Kabul Et", color = Color(0xFF141824)) }
                                        OutlinedButton(
                                            onClick = {
                                                runCatching {
                                                    val reply = PairingOffer.fromUri(pairingInput)
                                                    val (peer, sas) = store.finalizePairingReply(reply)
                                                    store.saveAt(storeFile)
                                                    storeVersion++
                                                    sasCode = sas
                                                    statusText = "Eşleşme tamamlandı: ${peer.displayName}"
                                                }.onFailure { statusText = "Hata: ${it.message}" }
                                            },
                                        ) { Text("Yanıtı Tamamla") }
                                    }
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                                    ) {
                                        Text(
                                            text = "SAS: $sasCode",
                                            fontFamily = FontFamily.Monospace,
                                            fontSize = 20.sp,
                                            fontWeight = FontWeight.Bold,
                                            color = BlazeGlassColors.SolarAmber,
                                        )
                                        OutlinedButton(onClick = {
                                            val off = store.createPairingOffer()
                                            store.saveAt(storeFile)
                                            storeVersion++
                                            generatedUri = off.toUri()
                                            statusText = "Teklif üretildi; PC'ye kopyalayın."
                                        }) { Text("QR Oluştur") }
                                    }
                                    if (generatedUri.isNotBlank()) {
                                        Box(modifier = Modifier.align(Alignment.CenterHorizontally)) {
                                            FireBondQrCode(payload = generatedUri, boxSize = 188.dp)
                                        }
                                        OutlinedButton(onClick = {
                                            val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                                            cm?.setPrimaryClip(ClipData.newPlainText("FireBond", generatedUri))
                                            statusText = "Yanıt URI panoya kopyalandı."
                                        }) { Text("URI Kopyala") }
                                    }
                                    Text(statusText, color = BlazeGlassColors.TextSecondary, fontSize = 12.sp)
                                }
                            }
                        }

                        items(activePeers, key = { it.peerId }) { peer ->
                            var lanEp by remember(peer.peerId) { mutableStateOf(peer.lastEndpoint) }
                            var tsEp by remember(peer.peerId) { mutableStateOf(peer.tailscaleEndpoint) }
                            BlazeGlassCard {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text("${peer.displayName} (${peer.peerId})", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                                        Button(
                                            colors = ButtonDefaults.buttonColors(containerColor = BlazeGlassColors.DangerBg),
                                            onClick = {
                                                store.revokePeer(peer.peerId)
                                                store.saveAt(storeFile)
                                                storeVersion++
                                            },
                                        ) { Text("İptal", color = BlazeGlassColors.DangerFg) }
                                    }
                                    OutlinedTextField(
                                        value = lanEp,
                                        onValueChange = { lanEp = it },
                                        label = { Text("LAN IP:47890") },
                                        modifier = Modifier.fillMaxWidth(),
                                        singleLine = true,
                                    )
                                    OutlinedTextField(
                                        value = tsEp,
                                        onValueChange = { tsEp = it },
                                        label = { Text("Tailscale 100.x:47890") },
                                        modifier = Modifier.fillMaxWidth(),
                                        singleLine = true,
                                    )
                                    OutlinedButton(onClick = {
                                        store.updateEndpoints(peer.peerId, lanEp, tsEp, peer.relayUrl)
                                        store.saveAt(storeFile)
                                        storeVersion++
                                    }) { Text("Uç Noktaları Kaydet") }
                                }
                            }
                        }
                    }
                }

                FireBondTab.Transfer -> {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            activePeers.forEachIndexed { idx, peer ->
                                FilterChip(
                                    selected = selectedPeerIdx == idx,
                                    onClick = { selectedPeerIdx = idx },
                                    label = { Text(peer.displayName) },
                                )
                            }
                        }
                        BlazeGlassCard {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(14.dp),
                            ) {
                                SolarFlareGauge(progress = transferProgress, active = transferActive)
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text("Solar Flare Şifreli Aktarım", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                                    Text(transferStatus, color = BlazeGlassColors.TextSecondary, fontSize = 12.sp)
                                    Button(
                                        colors = ButtonDefaults.buttonColors(containerColor = BlazeGlassColors.SolarAmber),
                                        onClick = { filePicker.launch(arrayOf("*/*")) },
                                    ) { Text("Dosya Seç ve Gönder", color = Color(0xFF141824)) }
                                }
                            }
                        }
                        BlazeGlassCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text("Anlık Pano Köprüsü", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                                OutlinedTextField(
                                    value = clipText,
                                    onValueChange = { clipText = it },
                                    label = { Text("PC panosuna gönderilecek metin") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                OutlinedButton(onClick = {
                                    val peer = activePeers.getOrNull(selectedPeerIdx) ?: return@OutlinedButton
                                    val txt = clipText
                                    if (txt.isBlank()) return@OutlinedButton
                                    scope.launch(Dispatchers.IO) {
                                        val res = runCatching {
                                            RelayClient.pushMessageToPeer(
                                                store,
                                                peer,
                                                FireBondMessage.ClipboardPush("text/plain", txt),
                                                relayUrl,
                                                preferTailscale,
                                            )
                                        }
                                        withContext(Dispatchers.Main) {
                                            transferStatus = res.fold(
                                                onSuccess = { "Pano gönderildi [$it]" },
                                                onFailure = { "Hata: ${it.message}" },
                                            )
                                        }
                                    }
                                }) { Text("PC Panosuna Gönder") }
                            }
                        }
                    }
                }

                FireBondTab.Digests -> {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Blaze AI Motion Raporları", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                            Button(
                                colors = ButtonDefaults.buttonColors(containerColor = BlazeGlassColors.SolarAmber),
                                onClick = {
                                    if (relayUrl.isBlank()) {
                                        digestStatus = "Önce Relay sekmesinden Relay URL ayarlayın."
                                        return@Button
                                    }
                                    digestStatus = "Şifreli posta kutusu kontrol ediliyor..."
                                    scope.launch(Dispatchers.IO) {
                                        val res = runCatching { RelayClient.pollAndOpenAll(store, relayUrl) }
                                        withContext(Dispatchers.Main) {
                                            res.onSuccess { msgs ->
                                                val incoming = msgs.mapNotNull { it.third as? FireBondMessage.AiDigest }
                                                if (incoming.isNotEmpty()) {
                                                    digests = (incoming + digests).distinctBy { it.digestId }.take(40)
                                                    val latest = incoming.first()
                                                    postDigestNotification(ctx, "${latest.character}: ${latest.title}", latest.summary)
                                                }
                                                digestStatus = "${incoming.size} yeni şifreli rapor çözüldü."
                                            }.onFailure { err ->
                                                digestStatus = "Hata: ${err.message}"
                                            }
                                        }
                                    }
                                },
                            ) { Text("Relay'den Çek", color = Color(0xFF141824)) }
                        }
                        if (digestStatus.isNotBlank()) {
                            Text(digestStatus, color = BlazeGlassColors.TextSecondary, fontSize = 12.sp)
                        }
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            items(digests, key = { it.digestId }) { d ->
                                BlazeGlassCard {
                                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                        Text("${d.character} · ${d.title}", color = BlazeGlassColors.SolarAmber, fontWeight = FontWeight.Bold)
                                        Text(d.summary, color = BlazeGlassColors.TextPrimary, fontSize = 13.sp)
                                        d.items.forEach { it ->
                                            Text("• [${it.source}] ${it.title}: ${it.detail}", color = BlazeGlassColors.TextSecondary, fontSize = 12.sp)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                FireBondTab.Relay -> {
                    BlazeGlassCard {
                        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text("Zero-Knowledge Cloudflare Relay & Tailscale", color = BlazeGlassColors.TextPrimary, fontWeight = FontWeight.SemiBold)
                            OutlinedTextField(
                                value = relayUrl,
                                onValueChange = { relayUrl = it },
                                label = { Text("https://firebond-relay.workers.dev") },
                                modifier = Modifier.fillMaxWidth(),
                                singleLine = true,
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text("Tailscale / WireGuard P2P Tercih Et", color = BlazeGlassColors.TextPrimary)
                                Switch(checked = preferTailscale, onCheckedChange = { preferTailscale = it })
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Button(
                                    colors = ButtonDefaults.buttonColors(containerColor = BlazeGlassColors.SolarAmber),
                                    onClick = {
                                        runCatching {
                                            if (relayUrl.isNotBlank()) RelayClient.validateRelayUrl(relayUrl) else ""
                                        }.onSuccess { clean ->
                                            relayUrl = clean
                                            prefs.edit()
                                                .putString("relay_url", clean)
                                                .putBoolean("prefer_tailscale", preferTailscale)
                                                .apply()
                                            relayStatus = "Relay ayarları kaydedildi."
                                        }.onFailure { err ->
                                            relayStatus = "Geçersiz URL: ${err.message}"
                                        }
                                    },
                                ) { Text("Kaydet", color = Color(0xFF141824)) }
                                OutlinedButton(onClick = {
                                    relayStatus = "Test ediliyor..."
                                    scope.launch(Dispatchers.IO) {
                                        val res = runCatching { RelayClient.healthCheck(relayUrl) }
                                        withContext(Dispatchers.Main) {
                                            relayStatus = res.fold(
                                                onSuccess = { "OK: $it" },
                                                onFailure = { "Hata: ${it.message}" },
                                            )
                                        }
                                    }
                                }) { Text("Bağlantıyı Test Et") }
                            }
                            if (relayStatus.isNotBlank()) {
                                Text(relayStatus, color = BlazeGlassColors.TextSecondary, fontSize = 12.sp)
                            }
                        }
                    }
                }
            }
            Spacer(modifier = Modifier.height(4.dp))
        }
    }
}

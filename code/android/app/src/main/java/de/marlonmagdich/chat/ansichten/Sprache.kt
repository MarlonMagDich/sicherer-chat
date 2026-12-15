package de.marlonmagdich.chat.ansichten

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowCircleUp
import androidx.compose.material.icons.filled.PauseCircle
import androidx.compose.material.icons.filled.PlayCircle
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Fehlertext
import de.marlonmagdich.chat.logik.Texte
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.klient.NachrichtAnsicht
import java.io.File
import java.util.UUID

/**
 * Voice recording (R-36): AAC in MP4, mono, max 5 minutes. The recording lives in
 * `cache/sprache/` only until it is sent or cancelled, then it is overwritten and deleted.
 */
class Sprachaufnahme(private val c: Context) {
    var laeuft by mutableStateOf(false)
        private set
    var sekunden by mutableIntStateOf(0)
        private set
    /** Reached 5 minutes: stopped automatically, waiting for „Senden“ or „Abbrechen“. */
    var amEnde by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)

    private var recorder: MediaRecorder? = null
    private var datei: File? = null
    private var start = 0L

    fun starten(): Boolean {
        fehler = null
        val f = neueDatei(c)
        val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(c) else @Suppress("DEPRECATION") MediaRecorder()
        return try {
            r.setAudioSource(MediaRecorder.AudioSource.MIC)
            r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            r.setAudioChannels(1)
            r.setAudioSamplingRate(22_050)
            r.setAudioEncodingBitRate(32_000)
            r.setMaxDuration(Texte.MAX_SPRACHE * 1000)
            r.setOutputFile(f.path)
            r.setOnInfoListener { _, was, _ ->
                if (was == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) {
                    sekunden = Texte.MAX_SPRACHE
                    amEnde = true
                    stopRecorder()
                }
            }
            r.prepare()
            r.start()
            recorder = r
            datei = f
            start = System.currentTimeMillis()
            sekunden = 0
            amEnde = false
            laeuft = true
            true
        } catch (_: Exception) {
            r.release()
            loeschen(f)
            fehler = "Die Aufnahme konnte nicht gestartet werden."
            false
        }
    }

    /** Elapsed seconds while recording (called by the UI clock). */
    fun ticken() {
        if (laeuft && !amEnde) sekunden = ((System.currentTimeMillis() - start) / 1000).toInt().coerceAtMost(Texte.MAX_SPRACHE)
    }

    private fun stopRecorder(): Boolean {
        val r = recorder ?: return true
        recorder = null
        return try {
            r.stop()
            true
        } catch (_: Exception) {
            // stop() throws if nothing usable was recorded (too short).
            false
        } finally {
            r.release()
        }
    }

    /** Stops and returns the recording with its length; the file is deleted right away. */
    fun beenden(): Pair<ByteArray, Int>? {
        val dauer = if (amEnde) Texte.MAX_SPRACHE * 1000L else System.currentTimeMillis() - start
        val ok = stopRecorder()
        val f = datei
        datei = null
        laeuft = false
        amEnde = false
        if (f == null) return null
        val daten = if (ok) runCatching { f.readBytes() }.getOrNull() else null
        loeschen(f)
        if (daten == null || daten.isEmpty()) {
            fehler = "Die Aufnahme war zu kurz."
            return null
        }
        return daten to ((dauer + 999) / 1000).toInt().coerceIn(1, Texte.MAX_SPRACHE)
    }

    /** Cancels and deletes the recording. */
    fun abbrechen() {
        stopRecorder()
        loeschen(datei)
        datei = null
        laeuft = false
        amEnde = false
    }

    companion object {
        fun ordner(c: Context) = File(c.cacheDir, "sprache")

        /** New target file; leftovers of an earlier run (process death) are wiped first. */
        fun neueDatei(c: Context): File {
            val o = ordner(c)
            o.listFiles()?.forEach { loeschen(it) }
            o.mkdirs()
            return File(o, "sprache-${UUID.randomUUID()}.m4a")
        }

        /** Overwrites and deletes a temporary file (same as the camera photo). */
        fun loeschen(f: File?) = Kamerafoto.loeschen(f)
    }
}

/** Composer bar while recording: discard, red dot, elapsed and remaining time, send. */
@Composable
fun AufnahmeLeiste(aufnahme: Sprachaufnahme, modell: ChatModell) {
    val bereich = rememberCoroutineScope()
    LaunchedEffect(aufnahme.laeuft) {
        while (aufnahme.laeuft) {
            aufnahme.ticken()
            delay(250)
        }
    }
    Row(
        Modifier.fillMaxWidth().testTag("aufnahme"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        IconButton({ aufnahme.abbrechen() }, Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("aufnahme-abbrechen")) {
            Icon(Icons.Outlined.Delete, contentDescription = "Aufnahme verwerfen", tint = Farbe.gefahr)
        }
        Box(Modifier.size(10.dp).background(if (aufnahme.amEnde) Farbe.leise else Farbe.gefahr, CircleShape))
        Column(Modifier.weight(1f)) {
            Text(Texte.aufnahme(aufnahme.sekunden), style = Schrift.text, color = Farbe.text, modifier = Modifier.testTag("aufnahme-zeit"))
            when {
                aufnahme.amEnde -> Text("Höchstens 5 Minuten – Aufnahme beendet.", style = Schrift.info.copy(fontSize = 12.sp), color = Farbe.leise)
                modell.einmal -> Text("Wird als Einmal-Nachricht gesendet", style = Schrift.info.copy(fontSize = 12.sp), color = Farbe.leise)
            }
        }
        IconButton(
            {
                val a = aufnahme.beenden() ?: return@IconButton
                bereich.launch { modell.spracheSenden(a.first, a.second) }
            },
            Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("aufnahme-senden"),
        ) {
            Icon(Icons.Filled.ArrowCircleUp, contentDescription = "Sprachnachricht senden", tint = Farbe.akzent, modifier = Modifier.size(32.dp))
        }
    }
}

/** Plays bytes from memory (no temporary file). */
private class Speicherquelle(private val daten: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= daten.size) return -1
        val n = minOf(size.toLong(), daten.size - position).toInt()
        System.arraycopy(daten, position.toInt(), buffer, offset, n)
        return n
    }

    override fun getSize() = daten.size.toLong()

    override fun close() {}
}

/** Play button, progress and length; [laden] fetches the decrypted audio on first play. */
@Composable
fun SprachSpieler(
    sekunden: Int,
    daten: ByteArray? = null,
    farbe: androidx.compose.ui.graphics.Color = Farbe.akzent,
    leise: androidx.compose.ui.graphics.Color = Farbe.leise,
    amEnde: (() -> Unit)? = null,
    laden: (suspend () -> ByteArray?)? = null,
) {
    val bereich = rememberCoroutineScope()
    var player by remember { mutableStateOf<MediaPlayer?>(null) }
    var spielt by remember { mutableStateOf(false) }
    var holt by remember { mutableStateOf(false) }
    var anteil by remember { mutableFloatStateOf(0f) }
    var position by remember { mutableIntStateOf(0) }
    DisposableEffect(Unit) { onDispose { player?.release() } }
    LaunchedEffect(spielt) {
        while (spielt) {
            player?.let { p ->
                runCatching {
                    position = p.currentPosition / 1000
                    if (p.duration > 0) anteil = p.currentPosition.toFloat() / p.duration
                }
            }
            delay(200)
        }
    }
    fun umschalten() {
        val p = player
        if (p != null) {
            if (spielt) p.pause() else p.start()
            spielt = !spielt
            return
        }
        bereich.launch {
            val d = daten ?: run {
                holt = true
                val x = laden?.invoke()
                holt = false
                x
            } ?: return@launch
            try {
                val neu = MediaPlayer().apply {
                    setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
                    setDataSource(Speicherquelle(d))
                    setOnCompletionListener {
                        spielt = false
                        anteil = 0f
                        position = 0
                        amEnde?.invoke()
                    }
                    prepare()
                    start()
                }
                player = neu
                spielt = true
            } catch (_: Exception) {
                spielt = false
            }
        }
    }
    Row(
        Modifier.widthIn(min = 220.dp).semantics(mergeDescendants = false) { contentDescription = "Sprachnachricht, ${Texte.dauer(sekunden)}" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        IconButton(::umschalten, Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("sprache-abspielen")) {
            if (holt) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = farbe)
            } else {
                Icon(
                    if (spielt) Icons.Filled.PauseCircle else Icons.Filled.PlayCircle,
                    contentDescription = if (spielt) "Pause" else "Sprachnachricht abspielen",
                    tint = farbe, modifier = Modifier.size(32.dp),
                )
            }
        }
        LinearProgressIndicator(progress = { anteil }, modifier = Modifier.weight(1f), color = farbe, trackColor = leise.copy(alpha = 0.5f), drawStopIndicator = {})
        Text(Texte.dauer(if (spielt) position else sekunden), style = Schrift.info, color = leise)
    }
}

/** Voice message in a chat bubble. */
@Composable
fun SprachAnhang(n: NachrichtAnsicht, sekunden: Int, modell: ChatModell) {
    var fehler by remember { mutableStateOf<String?>(null) }
    Column {
        // Own bubbles are accent-coloured: player in the bubble's text colour there.
        SprachSpieler(
            sekunden,
            farbe = if (n.eigen) Farbe.knopfText else Farbe.akzent,
            leise = if (n.eigen) Farbe.knopfText.copy(alpha = 0.8f) else Farbe.leise,
            laden = {
            try {
                modell.dateiLaden(n)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Die Sprachnachricht konnte nicht geladen werden.")
                null
            }
        })
        fehler?.let { Text(it, style = Schrift.info, color = Farbe.gefahr) }
    }
}

/** Temporary attachment files (camera photo, voice recording) – only ever in the app cache. */
object Temporaer {
    /** Wipes leftovers at app start (nothing is recording yet). */
    fun aufraeumen(c: Context) {
        for (o in listOf(Kamerafoto.ordner(c), Sprachaufnahme.ordner(c))) o.listFiles()?.forEach { Kamerafoto.loeschen(it) }
    }
}

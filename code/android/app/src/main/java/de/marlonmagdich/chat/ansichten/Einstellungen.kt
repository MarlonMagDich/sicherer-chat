package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import de.marlonmagdich.chat.dienste.Geraetewarnung
import de.marlonmagdich.chat.dienste.UnsicheresGeraet
import de.marlonmagdich.chat.dienste.QrCodeBild
import de.marlonmagdich.chat.dienste.QrScanner
import de.marlonmagdich.chat.gestaltung.Abschnitt
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.Meldungszeile
import de.marlonmagdich.chat.gestaltung.MitLadeAnzeige
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.Warnkasten
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.GeraeteModell
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import de.marlonmagdich.chat.logik.Speicherort
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import kotlinx.coroutines.launch
import uniffi.klient.GeraetAnsicht
import uniffi.klient.Klient
import uniffi.klient.Regel
import uniffi.klient.TorPhase
import uniffi.klient.dauerText
import uniffi.klient.kernVersion
import uniffi.klient.passphraseStaerke
import uniffi.klient.regelWahlNachAnsehen
import uniffi.klient.regelWahlUngesehen
import uniffi.klient.torTexte

/** Settings (port of Einstellungen.svelte, plus Tor, emergency passphrase, wipe, blocked). */
@Composable
fun EinstellungenAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { SicherheitsEinstellungen(k) }
    val nav = LokaleNavigation.current
    val c = LocalContext.current
    val uri = LocalUriHandler.current
    val bereich = rememberCoroutineScope()
    val version = remember { versuch0 { c.packageManager.getPackageInfo(c.packageName, 0).versionName } ?: "" }
    LaunchedEffect(modell) {
        modell.laden()
        modell.einladungenLaden()
    }
    fun oeffnen(url: String) {
        try {
            uri.openUri(url)
        } catch (_: Exception) {
            // No app for the link (e.g. no mail app): nothing to open.
        }
    }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Einstellungen")
        MitLadeAnzeige(modell.istLaden, Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("einstellungen")) {
                Karte {
                    Kartentitel("Benutzername")
                    Text(modell.name, style = Schrift.text.copy(fontSize = 20.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text, modifier = Modifier.testTag("eigener-name"))
                    Fliesstext("Unter diesem Namen finden dich deine Kontakte. Er lässt sich nicht ändern.", leise = true, klein = true)
                }

                Abschnitt("Geräte")
                Einstellungskarte("Meine Geräte", "Nutze dein Konto auf mehreren Geräten. Kontakte, Gruppen und Einstellungen bleiben überall gleich.") {
                    Knopf("Geräte verwalten", Modifier.testTag("geraete-verwalten"), Knopfart.ZWEIT) { nav.zu(Ziel.Geraete) }
                }

                Abschnitt("Einladungen")
                Einladungen(modell)

                Abschnitt("Sicherheit")
                Einstellungskarte("Entsperren", "Fingerabdruck/Gesicht, Passkey, Passphrase und automatisches Sperren.") {
                    Knopf("Entsperren einstellen", Modifier.testTag("entsperren-einstellen"), Knopfart.ZWEIT) { nav.zu(Ziel.Entsperren) }
                }
                BildschirmschutzKarte()
                UnsicherKarte()
                TorKarte(app)
                SicherheitsKarten(modell)
                Einstellungskarte("Sicherheitsprüfung", "KI-gestützte Sicherheitsprüfung, kein professionelles Audit.") {
                    Knopf("Mehr zur Sicherheit", Modifier.testTag("mehr-sicherheit"), Knopfart.ZWEIT) { nav.zu(Ziel.Sicherheit) }
                }
                Einstellungskarte("Rechtliches", "Was der Server speichert, welche Dienstleister beteiligt sind, wie du alles löschst und welche Regeln im Chat gelten.") {
                    Knopf("Datenschutzerklärung", art = Knopfart.ZWEIT) { oeffnen(Adressen.DATENSCHUTZ) }
                    Knopf("Impressum", art = Knopfart.ZWEIT) { oeffnen(Adressen.IMPRESSUM) }
                    Knopf("Nutzungsbedingungen", art = Knopfart.ZWEIT) { oeffnen(Adressen.NUTZUNGSBEDINGUNGEN) }
                }
                Einstellungskarte("Hilfe und Kontakt", "Fragen, Fehler oder Missbrauch melden: Schreib uns eine E-Mail. Nachrichten aus Chats meldest du direkt im Chat über „Melden“.") {
                    Knopf("E-Mail an den Support", Modifier.testTag("support"), Knopfart.ZWEIT) { oeffnen(Adressen.SUPPORT) }
                }
                if (modell.blockierte.isNotEmpty()) {
                    Einstellungskarte("Blockiert", "Kontaktanfragen dieser Konten werden verworfen. Nach dem Freigeben könnt ihr euch wieder hinzufügen.") {
                        modell.blockierte.forEach { b ->
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Fliesstext(b.name, Modifier.weight(1f))
                                TextKnopf("Freigeben") { bereich.launch { modell.blockierungAufheben(b) } }
                            }
                        }
                    }
                }

                Abschnitt("Konto")
                KontoLoeschenKarte(app, modell)
                modell.meldung?.let { Fliesstext(it, farbe = Farbe.gut) }
                Fehlerzeile(modell.fehler)
                Text("Sicherer Chat $version · Kern ${kernVersion()}", style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise)
                Knopf("Jetzt sperren", Modifier.testTag("jetzt-sperren"), Knopfart.ZWEIT) { bereich.launch { app.sperren() } }
            }
        }
    }
}

private inline fun <T> versuch0(block: () -> T): T? = try {
    block()
} catch (_: Exception) {
    null
}

@Composable
private fun Einladungen(modell: SicherheitsEinstellungen) {
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    var kopiert by remember { mutableStateOf<String?>(null) }
    Einstellungskarte("Einladung erstellen", "Mit einem Einladungscode kann sich jemand neu registrieren. Er gilt 7 Tage und nur einmal.") {
        val e = modell.neueEinladung
        val code = e?.code
        if (code != null) {
            val link = modell.einladungLink(code)
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                QrCodeBild(link, "QR-Code der Einladung")
            }
            SelectionContainer {
                Text(
                    code, style = Schrift.text.copy(fontFamily = FontFamily.Monospace), color = Farbe.text,
                    modifier = Modifier.semantics { contentDescription = "Einladungscode" }.testTag("einladungscode"),
                )
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                Knopf("Code kopieren", art = Knopfart.ZWEIT, breit = false) {
                    kopieren(c, code)
                    kopiert = "Code kopiert"
                }
                Knopf("Teilen", art = Knopfart.ZWEIT, breit = false) { teilen(c, link) }
            }
            kopiert?.let { Fliesstext(it, klein = true, farbe = Farbe.gut) }
        }
        Knopf(
            when {
                modell.laeuft -> "Wird erstellt …"
                modell.neueEinladung == null -> "Einladung erstellen"
                else -> "Weitere Einladung erstellen"
            },
            Modifier.testTag("einladung-erstellen"),
            aktiv = !modell.laeuft,
        ) { bereich.launch { modell.einladungErstellen() } }
    }
    val l = modell.einladungen
    if (l != null && l.einladungen.isNotEmpty()) {
        Einstellungskarte("Offene Einladungen", "${l.einladungen.size} von ${l.max} offen. Eine zurückgezogene Einladung kann niemand mehr nutzen.") {
            l.einladungen.forEach { e ->
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(e.code ?: "Auf einem anderen Gerät erstellt", style = Schrift.info.copy(fontSize = 13.sp, fontFamily = FontFamily.Monospace), color = Farbe.text)
                        Text(
                            "gültig bis ${Zeit.tagMonat((maxOf(0L, e.ablaufTag) * 86_400_000L).toULong())}",
                            style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise,
                        )
                    }
                    TextKnopf("Zurückziehen") { bereich.launch { modell.einladungZurueckziehen(e) } }
                }
            }
        }
    }
}

/** Tor card in the settings: always on (D-34), explanation, push note and live status. */
/** „Bildschirmschutz“ (BA-25 T01): FLAG_SECURE for the whole app, on by default, this device only. */
@Composable
fun BildschirmschutzKarte() {
    val c = LocalContext.current
    Einstellungskarte(
        "Bildschirmschutz",
        "Verhindert Bildschirmfotos und Bildschirmaufnahmen der App und verdeckt sie in der App-Übersicht. Gilt nur für dieses Gerät.",
    ) {
        Schalter("Bildschirmschutz", Geraeteeinstellungen.bildschirmschutz, tag = "bildschirmschutz") { an ->
            Geraeteeinstellungen.bildschirmschutzSetzen(c, an)
        }
        if (!Geraeteeinstellungen.bildschirmschutz) {
            Fliesstext("Ausgeschaltet: Andere Apps und Personen mit Zugriff auf dieses Gerät können Bildschirmfotos deiner Chats machen. Einmal-Nachrichten bleiben trotzdem geschützt.", klein = true)
        }
    }
}

/** Root check result and „Auf unsicheren Geräten nicht entsperren“ (BA-25 T04), this device only. */
@Composable
fun UnsicherKarte() {
    val c = LocalContext.current
    Karte(Modifier.testTag("unsicher-karte")) {
        if (Geraeteeinstellungen.verdacht) {
            Warnkasten(Geraetewarnung.BEFUND, Modifier.testTag("geraet-verdacht"))
        } else {
            Fliesstext(Geraetewarnung.OHNE_BEFUND, leise = true, klein = true)
        }
        Schalter(Geraetewarnung.EINSTELLUNG, Geraeteeinstellungen.unsicher == UnsicheresGeraet.SPERREN, tag = "unsicher-sperren") { an ->
            Geraeteeinstellungen.unsicherSetzen(c, if (an) UnsicheresGeraet.SPERREN else UnsicheresGeraet.WARNEN)
        }
        Fliesstext(Geraetewarnung.EINSTELLUNG_TEXT, leise = true, klein = true)
        Fliesstext(Geraetewarnung.GRUNDSATZ, leise = true, klein = true)
        Fliesstext(Geraetewarnung.PRUEFUNG, leise = true, klein = true)
    }
}

@Composable
fun TorKarte(app: AppModell) {
    val nav = LokaleNavigation.current
    val t = remember { torTexte() }
    Karte {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.Shield, contentDescription = null, tint = Farbe.text, modifier = Modifier.size(20.dp))
            Kartentitel(t.titel, Modifier.testTag("tor"))
        }
        Fliesstext(t.erklaerung, leise = true, klein = true)
        Fliesstext(t.pushHinweis, leise = true, klein = true)
        app.tor?.let { s ->
            if (s.phase == TorPhase.STARTET || s.phase == TorPhase.BLOCKIERT) {
                TorFortschritt(s)
            } else {
                Text(
                    s.text, style = Schrift.info.copy(fontSize = 13.sp),
                    color = if (s.phase == TorPhase.FEHLER) Farbe.gefahr else Farbe.leise,
                    modifier = Modifier.testTag("tor-status"),
                )
            }
        }
        Knopf(t.fehlerTitel, Modifier.testTag("verbindungsprobleme-oeffnen"), Knopfart.ZWEIT) { nav.zu(Ziel.Verbindungsprobleme) }
    }
}

/**
 * Security cards of the settings: emergency passphrase, failed attempts, self-destruct default
 * and changing the passphrase. (Screen protection: [BildschirmschutzKarte].)
 */
@Composable
fun SicherheitsKarten(modell: SicherheitsEinstellungen) {
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var alt by remember { mutableStateOf("") }
    var neu by remember { mutableStateOf("") }
    var neu2 by remember { mutableStateOf("") }
    Einstellungskarte(
        "Notfall-Passphrase",
        if (modell.notfall) {
            "Eingerichtet. Wer den Chat damit öffnet, sieht leere Listen – im Hintergrund wird alles gelöscht."
        } else {
            "Eine zweite Passphrase, die alles auf diesem Gerät löscht, wenn du zum Entsperren gezwungen wirst."
        },
    ) {
        Knopf("Notfall-Passphrase einstellen", Modifier.testTag("notfall-einstellen"), Knopfart.ZWEIT) { nav.zu(Ziel.Notfall) }
    }
    Einstellungskarte(
        "Nach Fehlversuchen löschen",
        "Wird die Passphrase zu oft falsch eingegeben, löscht die App alle Daten auf diesem Gerät. Nach 4 Fehlversuchen musst du ohnehin immer länger warten.",
    ) {
        Menueauswahl("Löschen", SicherheitsEinstellungen.LOESCHEN_NACH, modell.versuche?.loeschenNach, tag = "loeschen-nach", aktiv = !modell.laeuft) { n ->
            bereich.launch { modell.loeschenNachSetzen(n) }
        }
        Fliesstext("Achtung: Ohne zweites Gerät sind Chats und Kontakte danach endgültig weg.", klein = true)
    }
    modell.einstellungen?.selbstloeschen?.let { r ->
        Einstellungskarte("Selbstlöschung", "Standard für alle Chats ohne eigene Einstellung. Im Chat kannst du für euch beide etwas anderes festlegen.") {
            Menueauswahl(
                "Nach dem Lesen löschen nach",
                Texte.wahl(regelWahlNachAnsehen(), r.nachAnsehen).map { it to dauerText(it) },
                r.nachAnsehen, tag = "standard-nach-ansehen", aktiv = !modell.laeuft,
            ) { w -> bereich.launch { modell.selbstloeschenSetzen(Regel(w, r.ungesehen)) } }
            Menueauswahl(
                "Ungelesen löschen nach",
                Texte.wahl(regelWahlUngesehen(), r.ungesehen).map { it to dauerText(it) },
                r.ungesehen, tag = "standard-ungesehen", aktiv = !modell.laeuft,
            ) { w -> bereich.launch { modell.selbstloeschenSetzen(Regel(r.nachAnsehen, w)) } }
        }
    }
    val staerke = if (neu.isEmpty()) null else passphraseStaerke(neu)
    Einstellungskarte("Passphrase ändern", "Die Passphrase schützt nur dieses Gerät.") {
        Feld("Bisherige Passphrase", alt, { alt = it }, geheim = true, verdeckt = true, tag = "passphrase-alt")
        Feld("Neue Passphrase", neu, { neu = it }, info = staerke?.text ?: "Mindestens 12 Zeichen.", geheim = true, verdeckt = true, tag = "passphrase-neu")
        Feld(
            "Neue Passphrase wiederholen", neu2, { neu2 = it },
            info = if (neu2.isNotEmpty() && neu2 != neu) "Die Passphrasen stimmen nicht überein." else null,
            infoFarbe = Farbe.gefahr, geheim = true, verdeckt = true, tag = "passphrase-neu2",
        )
        Knopf(
            if (modell.laeuft) "Wird geändert …" else "Passphrase ändern", Modifier.testTag("passphrase-aendern"), Knopfart.ZWEIT,
            aktiv = alt.isNotEmpty() && (staerke?.stufe ?: 0u) >= 2u && neu == neu2, laeuft = modell.laeuft,
        ) {
            bereich.launch {
                if (modell.passphraseAendern(alt, neu)) {
                    alt = ""
                    neu = ""
                    neu2 = ""
                }
            }
        }
    }
}

/** Delete the account (server and this device), confirmed by typing the user name. */
@Composable
fun KontoLoeschenKarte(app: AppModell, modell: SicherheitsEinstellungen) {
    val bereich = rememberCoroutineScope()
    var loeschenOffen by remember { mutableStateOf(false) }
    var loeschName by remember { mutableStateOf("") }
    Einstellungskarte("Konto löschen", "Löscht dein Konto auf dem Server und alle Daten auf diesem Gerät. Das lässt sich nicht rückgängig machen.") {
        if (loeschenOffen) {
            Feld("Zur Bestätigung deinen Benutzernamen eingeben", loeschName, { loeschName = it }, tag = "loesch-name")
            Knopf(
                if (modell.laeuft) "Wird gelöscht …" else "Endgültig löschen", Modifier.testTag("konto-endgueltig-loeschen"),
                Knopfart.GEFAHR, aktiv = loeschName == modell.name, laeuft = modell.laeuft,
            ) {
                bereich.launch { if (modell.kontoLoeschen()) app.zurueckgesetzt("Dein Konto ist gelöscht.") }
            }
            Knopf("Abbrechen", art = Knopfart.ZWEIT) {
                loeschenOffen = false
                loeschName = ""
            }
        } else {
            Knopf("Konto löschen …", Modifier.testTag("konto-loeschen"), Knopfart.GEFAHR) { loeschenOffen = true }
        }
    }
}

/** Emergency passphrase (BA-19 T07). */
@Composable
fun NotfallAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { SicherheitsEinstellungen(k) }
    val bereich = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    var notfall by remember { mutableStateOf("") }
    LaunchedEffect(modell) { modell.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Notfall-Passphrase")
        MitLadeAnzeige(modell.istLaden, Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("notfall")) {
                Titel("Notfall-Passphrase")
                Fliesstext("Wirst du gezwungen, den Chat zu entsperren, gib statt deiner Passphrase die Notfall-Passphrase ein. Die App öffnet sich dann scheinbar normal, zeigt aber keine Chats und keine Kontakte – und löscht im Hintergrund alles auf diesem Gerät und meldet es vom Konto ab.")
                Fliesstext("Ehrlich gesagt: Wer genau hinsieht, merkt, dass etwas fehlt. Die Notfall-Passphrase schützt deine Chats, nicht unbedingt dich.", leise = true, klein = true)
                if (modell.notfall) {
                    Marke("Eingerichtet", Markenton.GUT)
                    Knopf("Notfall-Passphrase entfernen", art = Knopfart.ZWEIT, aktiv = !modell.laeuft) { bereich.launch { modell.notfallEntfernen() } }
                }
                Feld("Deine Passphrase", passphrase, { passphrase = it }, info = "Zur Bestätigung.", geheim = true, verdeckt = true, tag = "notfall-passphrase")
                val staerke = if (notfall.isEmpty()) null else passphraseStaerke(notfall)
                Feld(
                    if (modell.notfall) "Neue Notfall-Passphrase" else "Notfall-Passphrase", notfall, { notfall = it },
                    info = staerke?.text ?: "Muss sich von deiner Passphrase unterscheiden. Mindestens 12 Zeichen.",
                    geheim = true, verdeckt = true, tag = "notfall-neu",
                )
                Knopf(
                    if (modell.laeuft) "Wird gespeichert …" else "Notfall-Passphrase speichern", Modifier.testTag("notfall-speichern"),
                    aktiv = passphrase.isNotEmpty() && (staerke?.stufe ?: 0u) >= 2u && notfall != passphrase,
                    laeuft = modell.laeuft,
                ) {
                    bereich.launch {
                        if (modell.notfallSetzen(passphrase, notfall)) {
                            passphrase = ""
                            notfall = ""
                        }
                    }
                }
                modell.meldung?.let { Fliesstext(it, farbe = Farbe.gut) }
                Fehlerzeile(modell.fehler)
            }
        }
    }
}

/** Static security page (port of Sicherheit.svelte; the device check card follows later). */
@Composable
fun SicherheitAnsicht(app: AppModell, k: Klient) {
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Sicherheit")
        Blatt(Modifier.testTag("sicherheit")) {
            Titel("Sicherheit")
            Karte {
                Kartentitel("KI-gestützte Sicherheitsprüfung, kein professionelles Audit")
                Fliesstext("Vor dem Start hat ein Team aus KI-Agenten das System anhand eines schriftlichen Bedrohungsmodells geprüft. Gefundene Schwachstellen wurden behoben oder mit Begründung als Restrisiko festgehalten.")
                Fliesstext("Ein unabhängiges, professionelles Audit hat nicht stattgefunden.", leise = true)
            }
            Karte {
                Kartentitel("So wird geschützt")
                listOf(
                    "Ende-zu-Ende-Verschlüsselung mit dem Standardprotokoll MLS (RFC 9420); nur eure Geräte können Nachrichten lesen.",
                    "Schlüsselaustausch hybrid aus X25519 und ML-KEM-768, damit spätere Quantencomputer mitgeschnittene Nachrichten nicht entschlüsseln können.",
                    "Konten und Geräte sind zusätzlich mit ML-DSA-65 unterschrieben. Die Signaturen einzelner Nachrichten sind vorerst klassisch (Ed25519).",
                    "Mit der Sicherheitsnummer oder dem QR-Code prüfst du, dass du wirklich mit deinem Kontakt schreibst.",
                    "Die Verbindung läuft immer über Tor; der Server sieht nicht, von welcher IP-Adresse du kommst.",
                ).forEach { Fliesstext("• $it") }
            }
            Karte {
                Kartentitel("Nur auf diesem Gerät")
                Fliesstext(Speicherort.BACKUP_TEXT)
                Fliesstext("Mitteilungen zeigen nur „Neue Nachricht“ – ohne Absender, Chatnamen oder Inhalt, auch nicht auf dem Sperrbildschirm.")
            }
            Karte {
                Kartentitel("Was der Server sieht")
                Fliesstext("Der Server kann Nachrichten und Dateien nicht lesen. Er sieht aber Benutzernamen, wann und wie viel übertragen wird und welches Gerät welche Postfächer abruft.")
            }
        }
    }
}

/** Own devices (port of Geraete.svelte). */
@Composable
fun GeraeteAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { GeraeteModell(k) }
    val bereich = rememberCoroutineScope()
    var offen by remember { mutableStateOf<Long?>(null) }
    var neuerName by remember { mutableStateOf("") }
    var entfernen by remember { mutableStateOf<GeraetAnsicht?>(null) }
    LaunchedEffect(modell) { modell.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Geräte")
        MitLadeAnzeige(modell.istLaden, Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("geraete")) {
                Titel("Geräte")
                Fliesstext("Alle deine Geräte gehören zum selben Konto. Jedes bekommt deine Nachrichten, Kontakte und Gruppen.")
                Meldungszeile(modell.meldung)
                Fehlerzeile(modell.fehler)
                if (!modell.geladen) Fliesstext("Geräte werden geladen …", leise = true)
                modell.geraete.forEach { g ->
                    Karte(Modifier.testTag("geraet-${g.id}")) {
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Text(GeraeteModell.name(g), style = Schrift.text.copy(fontWeight = FontWeight.SemiBold), color = Farbe.text, modifier = Modifier.weight(1f))
                            TextKnopf("Ändern") {
                                offen = if (offen == g.id) null else g.id
                                neuerName = g.name
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                            if (g.dieses) Marke("Dieses Gerät")
                            Text("Hinzugefügt am ${Zeit.ausTag(g.tag)}", style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise)
                        }
                        if (offen == g.id) {
                            Feld("Gerätename", neuerName, { neuerName = it.take(40) }, platzhalter = "z. B. Tablet", tag = "geraetename")
                            Knopf("Umbenennen", art = Knopfart.ZWEIT, aktiv = neuerName.isNotBlank()) {
                                bereich.launch {
                                    modell.umbenennen(g, neuerName)
                                    offen = null
                                }
                            }
                            if (!g.dieses) {
                                Fliesstext(
                                    "Das Gerät verliert sofort den Zugang zu deinen Chats und kann keine neuen Nachrichten mehr lesen. Beim nächsten Verbinden löscht es alle Chat-Daten – auch wenn du es verloren hast.",
                                    klein = true,
                                )
                                Knopf("Gerät entfernen", art = Knopfart.GEFAHR) { entfernen = g }
                            }
                        }
                    }
                }
                Karte {
                    Kartentitel("Gerät hinzufügen")
                    when (val z = modell.koppeln) {
                        GeraeteModell.Koppeln.Aus -> {
                            Fliesstext("Verbinde ein weiteres Handy oder Tablet mit deinem Konto.", klein = true)
                            Knopf("Gerät hinzufügen", Modifier.testTag("geraet-hinzufuegen")) { modell.scannenStarten() }
                        }
                        GeraeteModell.Koppeln.Scannen -> {
                            Fliesstext("Öffne Sicherer Chat auf dem neuen Gerät, wähle „Mit bestehendem Konto verbinden“ und scanne den angezeigten Code.", klein = true)
                            QrScanner { text, _ -> modell.gescannt(text) }
                            Knopf("Abbrechen", art = Knopfart.ZWEIT) { modell.abbrechen() }
                        }
                        GeraeteModell.Koppeln.Laeuft -> {
                            Fliesstext("Code gelesen. Lege auf dem neuen Gerät jetzt die Passphrase fest …", klein = true)
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Farbe.text)
                        }
                        is GeraeteModell.Koppeln.Fertig -> Fliesstext(z.text, farbe = Farbe.gut)
                    }
                }
            }
        }
    }
    entfernen?.let { g ->
        Rueckfrage(
            "Gerät entfernen?",
            text = "${GeraeteModell.name(g)} verliert sofort den Zugang und löscht beim nächsten Verbinden alle Chat-Daten.",
            bestaetigen = "Gerät entfernen",
            onSchliessen = { entfernen = null },
        ) {
            bereich.launch {
                modell.entfernen(g)
                offen = null
            }
        }
    }
}

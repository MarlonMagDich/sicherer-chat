package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.MitLadeAnzeige
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import de.marlonmagdich.chat.logik.Texte
import kotlinx.coroutines.launch
import uniffi.klient.Klient
import uniffi.klient.Regel
import uniffi.klient.dauerText
import uniffi.klient.passphraseStaerke
import uniffi.klient.regelWahlNachAnsehen
import uniffi.klient.regelWahlUngesehen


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

package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.PassphraseWahl
import de.marlonmagdich.chat.logik.Quittungstexte
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import de.marlonmagdich.chat.logik.Texte
import kotlinx.coroutines.launch
import uniffi.klient.Klient
import uniffi.klient.Regel
import uniffi.klient.dauerText
import uniffi.klient.regelWahlNachAnsehen
import uniffi.klient.regelWahlUngesehen


/** Read receipts and typing for all chats (AE-23), with the group hint (AU-41). */
@Composable
fun QuittungenGlobal(modell: SicherheitsEinstellungen) {
    val bereich = rememberCoroutineScope()
    Karte(Modifier.testTag("quittungen-karte")) {
        val quittungen = modell.quittungen
        if (quittungen != null) {
            Schalter(Quittungstexte.TITEL, quittungen, tag = "lesebestaetigungen") { an ->
                bereich.launch { modell.quittungenSetzen(an) }
            }
        } else {
            Fliesstext(Quittungstexte.TITEL)
            Fehlerzeile(modell.quittungenFehler)
            Knopf("Erneut versuchen", Modifier.testTag("lesebestaetigungen-laden"), Knopfart.ZWEIT, aktiv = !modell.quittungenLaedt) {
                bereich.launch { modell.quittungenLaden() }
            }
        }
        Fliesstext(Quittungstexte.GLOBAL, leise = true, klein = true)
        Fliesstext(Quittungstexte.EINZELN, leise = true, klein = true)
        Fliesstext(Quittungstexte.GRUPPE, leise = true, klein = true)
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
    var regelEntwurf by remember { mutableStateOf<Regel?>(null) }
    var regelSpeichert by remember { mutableStateOf(false) }
    var regelGespeichert by remember { mutableStateOf(false) }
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
    if (!modell.geladen) Geruest(Geruestart.KARTEN)
    if (modell.geladen) QuittungenGlobal(modell)
    if (modell.geladen) Einstellungskarte(
        "Nach Fehlversuchen löschen",
        "Wird die Passphrase zu oft falsch eingegeben, löscht die App alle Daten auf diesem Gerät. Nach 4 Fehlversuchen musst du ohnehin immer länger warten.",
    ) {
        Menueauswahl("Löschen", SicherheitsEinstellungen.LOESCHEN_NACH, modell.versuche?.loeschenNach, tag = "loeschen-nach", aktiv = !modell.laeuft) { n ->
            bereich.launch { modell.loeschenNachSetzen(n) }
        }
        Fliesstext("Achtung: Ohne zweites Gerät sind Chats und Kontakte danach endgültig weg.", klein = true)
    }
    modell.einstellungen?.selbstloeschen?.let { gespeichert ->
        // AE-20: choose, then save explicitly (spinner, confirmation, unsaved-changes notice).
        val r = regelEntwurf ?: gespeichert
        val geaendert = r != gespeichert
        Einstellungskarte("Selbstlöschung", "Standard für alle Chats ohne eigene Einstellung. Im Chat kannst du für euch beide etwas anderes festlegen.") {
            Menueauswahl(
                "Nach dem Lesen löschen nach",
                Texte.wahl(regelWahlNachAnsehen(), r.nachAnsehen).map { it to dauerText(it) },
                r.nachAnsehen, tag = "standard-nach-ansehen", aktiv = !regelSpeichert,
            ) { w -> regelEntwurf = Regel(w, r.ungesehen); regelGespeichert = false }
            Menueauswahl(
                "Ungelesen löschen nach",
                Texte.wahl(regelWahlUngesehen(), r.ungesehen).map { it to dauerText(it) },
                r.ungesehen, tag = "standard-ungesehen", aktiv = !regelSpeichert,
            ) { w -> regelEntwurf = Regel(r.nachAnsehen, w); regelGespeichert = false }
            if (geaendert && !regelSpeichert) {
                Fliesstext("Ungespeicherte Änderungen – speichern oder verwerfen?", Modifier.testTag("regel-ungespeichert"), klein = true, farbe = Farbe.gefahr)
            }
            Knopf(
                if (regelSpeichert) "Wird gespeichert …" else "Speichern", Modifier.testTag("standardregel-speichern"),
                aktiv = geaendert && !regelSpeichert, laeuft = regelSpeichert,
            ) {
                bereich.launch {
                    regelSpeichert = true
                    if (modell.selbstloeschenSetzen(r)) {
                        regelEntwurf = null
                        regelGespeichert = true
                    }
                    regelSpeichert = false
                }
            }
            if (geaendert && !regelSpeichert) {
                Knopf("Verwerfen", art = Knopfart.ZWEIT) { regelEntwurf = null }
            }
            if (regelGespeichert) {
                Fliesstext("✓ Gespeichert", Modifier.testTag("standardregel-gespeichert"), farbe = Farbe.gut)
            }
        }
    }
    Einstellungskarte("Passphrase ändern", "Die Passphrase schützt nur dieses Gerät. Die neue wird zufällig erzeugt – erzeuge so oft neu, bis sie dir gefällt.") {
        Feld("Bisherige Passphrase", alt, { alt = it }, geheim = true, verdeckt = true, tag = "passphrase-alt")
        PassphraseWahlAnsicht(
            modell.neuePassphrase, "Neue Passphrase", "Passphrase ändern", "Wird geändert …", "passphrase-aendern",
            laeuft = modell.laeuft, aktiv = alt.isNotEmpty(), fehler = modell.fehler,
        ) {
            bereich.launch { if (modell.passphraseAendern(alt)) alt = "" }
        }
    }
}

/**
 * Generated new passphrase (AE-19): word list, „Neue Wörter erzeugen“ (unlimited), copy, then the
 * recall questions as in registration and the save button. No free-text input.
 */
@Composable
fun PassphraseWahlAnsicht(
    wahl: PassphraseWahl,
    titel: String,
    knopf: String,
    laeuftText: String,
    tag: String,
    laeuft: Boolean,
    aktiv: Boolean,
    fehler: String?,
    speichern: () -> Unit,
) {
    val abfrage = wahl.abfrage
    if (abfrage == null) {
        PassphraseKarte(wahl.vorschlag, titel, "Neue Wörter erzeugen", alsKarte = false) { wahl.neuErzeugen() }
        Fehlerzeile(fehler)
        Knopf("Weiter", Modifier.testTag("passphrase-weiter"), Knopfart.ZWEIT) { wahl.zurAbfrage() }
        return
    }
    Text("Hast du sie gespeichert?", style = Schrift.knopf, color = Farbe.text)
    Fliesstext("Beantworte die Fragen mit der gespeicherten neuen Passphrase.", leise = true, klein = true)
    abfrage.fragen.forEach { f ->
        Feld(
            f.text, wahl.antworten[f.id] ?: "", { wahl.antworten[f.id] = it },
            geheim = true,
            tastatur = if (f.id < 0) KeyboardType.Number else KeyboardType.Password,
            tag = if (f.id < 0) "passphrase-abfrage-zahl" else "passphrase-abfrage-${f.id}",
        )
    }
    Fehlerzeile(fehler)
    Knopf(
        if (laeuft) laeuftText else knopf, Modifier.testTag(tag),
        aktiv = aktiv && wahl.abfrageVollstaendig, laeuft = laeuft,
    ) { speichern() }
    Knopf("Wörter noch einmal zeigen", Modifier.testTag("passphrase-zeigen"), Knopfart.ZWEIT) { wahl.zurueck() }
}

/** Emergency passphrase (BA-19 T07). */
@Composable
fun NotfallAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { SicherheitsEinstellungen(k) }
    val bereich = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    LaunchedEffect(modell) { modell.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Notfall-Passphrase")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("notfall")) {
                Titel("Notfall-Passphrase")
                Fliesstext("Wirst du gezwungen, den Chat zu entsperren, gib statt deiner Passphrase die Notfall-Passphrase ein. Die App öffnet sich dann scheinbar normal, zeigt aber keine Chats und keine Kontakte – und löscht im Hintergrund alles auf diesem Gerät und meldet es vom Konto ab.")
                Fliesstext("Ehrlich gesagt: Wer genau hinsieht, merkt, dass etwas fehlt. Die Notfall-Passphrase schützt deine Chats, nicht unbedingt dich.", leise = true, klein = true)
                if (!modell.geladen) {
                    Geruest(Geruestart.ZEILEN, anzahl = 1)
                } else if (modell.notfall) {
                    Marke("Eingerichtet", Markenton.GUT)
                    Knopf("Notfall-Passphrase entfernen", art = Knopfart.ZWEIT, aktiv = !modell.laeuft) { bereich.launch { modell.notfallEntfernen() } }
                }
                Feld("Deine Passphrase", passphrase, { passphrase = it }, info = "Zur Bestätigung.", geheim = true, verdeckt = true, tag = "notfall-passphrase")
                PassphraseWahlAnsicht(
                    modell.neueNotfall, if (modell.notfall) "Neue Notfall-Passphrase" else "Notfall-Passphrase",
                    "Notfall-Passphrase speichern", "Wird gespeichert …", "notfall-speichern",
                    laeuft = modell.laeuft, aktiv = passphrase.isNotEmpty(), fehler = modell.fehler,
                ) {
                    bereich.launch { if (modell.notfallSetzen(passphrase)) passphrase = "" }
                }
                modell.meldung?.let { Fliesstext(it, farbe = Farbe.gut) }
            }
        }
    }
}

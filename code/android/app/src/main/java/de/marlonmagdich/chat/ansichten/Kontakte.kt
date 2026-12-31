package de.marlonmagdich.chat.ansichten

import androidx.compose.runtime.DisposableEffect
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.dienste.QrCodeBild
import de.marlonmagdich.chat.dienste.QrQuelle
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
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.KontaktHinzufuegen
import de.marlonmagdich.chat.logik.KontakteModell
import de.marlonmagdich.chat.logik.SicherheitsnummerModell
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.launch
import uniffi.klient.Geraetestufe
import uniffi.klient.Klient
import uniffi.klient.Kontaktzustand

/** Contacts hub (port of Kontakte.svelte). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun KontakteAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { KontakteModell(k) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var aktualisiert by remember { mutableStateOf(false) }
    LaunchedEffect(modell, app.kontakteStand) { modell.laden() }
    LaunchedEffect(modell.suche) { modell.suchen() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Kontakte")
        PullToRefreshBox(
            isRefreshing = aktualisiert,
            onRefresh = {
                bereich.launch {
                    aktualisiert = true
                    modell.laden()
                    aktualisiert = false
                }
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
        ) {
            Box(Modifier.fillMaxSize()) {
                Blatt(Modifier.testTag("kontakte")) {
                    modell.anfragenText?.let { t ->
                        Karte(Modifier.clickable(role = Role.Button) { nav.zu(Ziel.Anfragen) }.testTag("anfragen")) {
                            Kartentitel(t)
                            Fliesstext("Ansehen und annehmen oder ablehnen", leise = true, klein = true)
                        }
                    }
                    Karte {
                        Kartentitel("Kontakt hinzufügen")
                        Knopf("Persönlich (QR)", Modifier.testTag("per-qr")) { nav.zu(Ziel.KontaktQr) }
                        Knopf("Per Benutzername", Modifier.testTag("per-name"), Knopfart.ZWEIT) { nav.zu(Ziel.KontaktName) }
                        Knopf("Per Einladungscode", Modifier.testTag("per-code"), Knopfart.ZWEIT) { nav.zu(Ziel.KontaktCode()) }
                    }
                    if (modell.kontakte.isNotEmpty()) {
                        Feld(
                            "Kontakte durchsuchen", modell.suche, { modell.suche = it },
                            info = "Die Suche läuft nur auf diesem Gerät.", platzhalter = "Name", tag = "suche",
                        )
                    }
                    if (!modell.geladen) {
                        Geruest(Geruestart.ZEILEN)
                    } else if (modell.sichtbar.isEmpty()) {
                        Fliesstext(if (modell.kontakte.isEmpty()) "Noch keine Kontakte." else "Kein Kontakt passt zur Suche.", leise = true)
                    }
                    Fehlerzeile(modell.fehler)
                    Column {
                        modell.sichtbar.forEach { kk ->
                            // Listed contacts = who a screenshot of this screen concerns (AE-20).
                            DisposableEffect(kk.gruppe) {
                                app.sicht.zeileSichtbar(kk.gruppe, "Kontaktliste")
                                onDispose { app.sicht.zeileWeg(kk.gruppe) }
                            }
                            Row(
                                Modifier.fillMaxWidth().heightIn(min = Tokens.TIPPFLAECHE.dp)
                                    .clickable(role = Role.Button) { nav.zu(Ziel.Kontakt(kk.gruppe)) }
                                    .padding(vertical = 6.dp).testTag("kontakt-${kk.name}"),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(kk.name, style = Schrift.text.copy(fontWeight = FontWeight.SemiBold), color = Farbe.text, modifier = Modifier.weight(1f))
                                ZustandMarke(kk.zustand)
                                if (kk.neuesGeraet) Marke("Neues Gerät", Markenton.GEFAHR)
                            }
                            HorizontalDivider(color = Farbe.rand)
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun ZustandMarke(z: Kontaktzustand) {
    Marke(
        Texte.zustand(z),
        when (z) {
            Kontaktzustand.VERIFIZIERT -> Markenton.GUT
            Kontaktzustand.SCHLUESSEL_GEAENDERT -> Markenton.GEFAHR
            Kontaktzustand.UNVERIFIZIERT -> Markenton.NEUTRAL
        },
    )
}

/** Contact detail: device type, key change, safety number, report/block, delete. */
@Composable
fun KontaktDetail(app: AppModell, k: Klient, gruppe: String) {
    val modell = remember(k) { KontakteModell(k) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var stufe by remember { mutableStateOf<Geraetestufe?>(null) }
    var fehler by remember { mutableStateOf<String?>(null) }
    var loeschenFragen by remember { mutableStateOf(false) }
    var blockierenFragen by remember { mutableStateOf(false) }
    LaunchedEffect(modell, app.kontakteStand) {
        modell.laden()
        modell.kontakt(gruppe)?.let { stufe = modell.stufe(it.name) }
    }
    val kk = modell.kontakt(gruppe)
    Column(Modifier.fillMaxSize()) {
        Kopfzeile(kk?.name ?: "Kontakt")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("kontakt-detail")) {
                if (kk != null) {
                    Titel(kk.name)
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        ZustandMarke(kk.zustand)
                        stufe?.let { GeraetestufeMarke(it) }
                        Text(if (kk.geraete == 1u) "1 Gerät" else "${kk.geraete} Geräte", style = Schrift.info, color = Farbe.leise)
                    }
                    if (kk.neuesGeraet) NeuesGeraetHinweis(app, kk.name, kk.gruppe)
                    if (kk.zustand == Kontaktzustand.SCHLUESSEL_GEAENDERT) {
                        WarnKarte {
                            Kartentitel("Schlüssel geändert")
                            Fliesstext("Die Schlüssel von ${kk.name} haben sich geändert – etwa durch ein neues Gerät oder eine Neuinstallation, im schlimmsten Fall durch einen Angriff. Der Chat ist pausiert, bis du die Änderung bestätigst.")
                            Knopf("Bestätigen") {
                                bereich.launch { fehler = modell.aktion { it.schluesselwechselBestaetigen(gruppe) } }
                            }
                        }
                    }
                    Knopf("Chat öffnen", Modifier.testTag("chat-oeffnen"), Knopfart.ZWEIT) { nav.zu(Ziel.Chat(gruppe)) }
                    StummKarte(k, gruppe, app.kontakteStand, gruppenchat = false)
                    QuittungKarte(app, k, gruppe, gruppenchat = false)
                    Karte {
                        Abschnitt("Sicherheitsnummer")
                        Fliesstext(
                            "Vergleicht diese Nummer auf beiden Geräten – persönlich oder über einen anderen sicheren Weg. Stimmt sie überein, spricht niemand dazwischen.",
                            klein = true,
                        )
                        Knopf("Sicherheitsnummer anzeigen", Modifier.testTag("sicherheitsnummer-oeffnen"), Knopfart.ZWEIT) {
                            nav.zu(Ziel.Sicherheitsnummer(gruppe, kk.name))
                        }
                    }
                    Karte {
                        Kartentitel("Melden oder blockieren")
                        Fliesstext(
                            "Wenn ${kk.name} dich belästigt oder dir Spam schickt: Mit „Melden“ schickst du ausgewählte Nachrichten verschlüsselt an den Betreiber. „Blockieren“ löscht den Chat; Kontaktanfragen von ${kk.name} werden danach unbemerkt verworfen.",
                            klein = true,
                        )
                        Knopf("Melden", Modifier.testTag("melden"), Knopfart.ZWEIT) { nav.zu(Ziel.Melden(gruppe)) }
                        Knopf("Kontakt blockieren", art = Knopfart.GEFAHR) { blockierenFragen = true }
                    }
                    Karte {
                        Kartentitel("Kontakt löschen")
                        Fliesstext(
                            "Der gemeinsame Chat wird auf dem Server und auf diesem Gerät entfernt. ${kk.name} kann dir danach nicht mehr schreiben, bis ihr euch neu hinzufügt.",
                            klein = true,
                        )
                        Knopf("Kontakt löschen", art = Knopfart.GEFAHR) { loeschenFragen = true }
                    }
                    Fehlerzeile(fehler)
                } else if (modell.geladen) {
                    Fliesstext("Dieser Kontakt ist nicht mehr vorhanden.", leise = true)
                } else {
                    Geruest(Geruestart.KARTEN)
                }
            }
        }
    }
    if (loeschenFragen) {
        Rueckfrage("Kontakt endgültig löschen?", bestaetigen = "Endgültig löschen", onSchliessen = { loeschenFragen = false }) {
            bereich.launch {
                fehler = modell.aktion("Der Kontakt konnte nicht gelöscht werden.") { it.kontaktLoeschen(gruppe) }
                if (fehler == null) nav.zurueck()
            }
        }
    }
    if (blockierenFragen) {
        Rueckfrage("Kontakt endgültig blockieren?", bestaetigen = "Endgültig blockieren", onSchliessen = { blockierenFragen = false }) {
            bereich.launch {
                fehler = modell.aktion("Das hat nicht geklappt. Bitte versuche es noch einmal.") { it.kontaktBlockieren(gruppe) }
                if (fehler == null) nav.zurueck()
            }
        }
    }
}

/** Safety number of a contact (own screen on Android; on iOS a card in the contact detail). */
@Composable
fun SicherheitsnummerAnsicht(app: AppModell, k: Klient, gruppe: String, name: String) {
    val modell = remember(k, gruppe) { SicherheitsnummerModell(k, gruppe, name) }
    var zustand by remember { mutableStateOf<Kontaktzustand?>(null) }
    var stand by remember { mutableStateOf(0) }
    LaunchedEffect(gruppe, stand, app.kontakteStand) {
        zustand = versuch { k.kontakte().firstOrNull { it.gruppe == gruppe } }?.zustand
    }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Sicherheitsnummer")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("sicherheitsnummer-ansicht")) {
                Titel(name)
                zustand?.let { ZustandMarke(it) }
                SicherheitsnummerKarte(modell, zustand ?: Kontaktzustand.UNVERIFIZIERT) { stand++ }
            }
        }
    }
}

/** Safety number card (port of Sicherheitsnummer.svelte). */
@Composable
fun SicherheitsnummerKarte(modell: SicherheitsnummerModell, zustand: Kontaktzustand, geaendert: () -> Unit) {
    val bereich = rememberCoroutineScope()
    var scannen by remember { mutableStateOf(false) }
    LaunchedEffect(modell) { modell.laden() }
    Karte {
        Abschnitt("Sicherheitsnummer")
        Fliesstext(
            "Vergleicht diese Nummer auf beiden Geräten – persönlich oder über einen anderen sicheren Weg. Stimmt sie überein, spricht niemand dazwischen.",
            klein = true,
        )
        val a = modell.ansicht
        if (zustand == Kontaktzustand.SCHLUESSEL_GEAENDERT) {
            Fliesstext("Die Schlüssel von ${modell.name} haben sich geändert. Bestätige die Änderung, bevor du neu verifizierst.", klein = true, farbe = Farbe.gefahr)
        } else if (a != null) {
            Column(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = "Sicherheitsnummer" }.testTag("sicherheitsnummer"),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                a.bloecke.chunked(4).forEach { zeile ->
                    Row(Modifier.fillMaxWidth()) {
                        zeile.forEach { b ->
                            Text(b, style = Schrift.text.copy(fontFamily = FontFamily.Monospace), color = Farbe.text, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
                        }
                        repeat(4 - zeile.size) { Text("", Modifier.weight(1f)) }
                    }
                }
            }
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                QrCodeBild(a.qr, "QR-Code der Sicherheitsnummer")
            }
            Kartentitel("QR-Code des Kontakts scannen")
            if (scannen) {
                QrScanner { text, quelle ->
                    if (modell.gescannt(text, quelle == QrQuelle.FOTO)) {
                        scannen = false
                        geaendert()
                        true
                    } else {
                        false
                    }
                }
            } else {
                Knopf("Scannen", art = Knopfart.ZWEIT) { scannen = true }
            }
            if (zustand != Kontaktzustand.VERIFIZIERT) {
                Knopf("Als verifiziert markieren", Modifier.testTag("als-verifiziert"), Knopfart.ZWEIT) {
                    bereich.launch { if (modell.alsVerifiziert()) geaendert() }
                }
            }
        } else if (modell.fehler == null) {
            Geruest(Geruestart.ZEILEN, anzahl = 2)
        }
        Meldungszeile(modell.meldung)
        Fehlerzeile(modell.fehler)
    }
}

/** Scanner of both ways to add a contact: reads personal QR codes and invitations (FE-16). */
@Composable
private fun KontaktScanner(modell: KontaktHinzufuegen) {
    QrScanner { text, quelle ->
        modell.gescannt(text, quelle == QrQuelle.FOTO)
        true
    }
    if (modell.laeuft) Fliesstext("Bitte warten …", leise = true, klein = true)
}

/** In person by QR (port of KontaktQr.svelte). */
@Composable
fun KontaktQrAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { KontaktHinzufuegen(k) }
    val bereich = rememberCoroutineScope()
    LaunchedEffect(modell) { modell.qrErzeugen() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Persönlich hinzufügen")
        Blatt(Modifier.testTag("kontakt-qr")) {
            Titel("Persönlich hinzufügen")
            Fliesstext("Trefft ihr euch, scannt eine Person den QR-Code der anderen. Danach seid ihr gegenseitig verifiziert.")
            // Scanner first: below the own QR code it was off the screen (FE-16).
            Karte {
                Kartentitel("Code deines Kontakts")
                KontaktScanner(modell)
                Meldungszeile(modell.meldung)
                Fehlerzeile(modell.fehler)
            }
            Karte {
                Kartentitel("Mein QR-Code")
                Fliesstext("Lass diesen Code von deinem Kontakt scannen. Er gilt 15 Minuten und nur einmal.", klein = true)
                modell.eigenerQr?.let { qr ->
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                        QrCodeBild(qr, "Mein Kontakt-QR-Code")
                    }
                    modell.qrGueltigBisMs?.let { Fliesstext("Gültig bis ${Zeit.uhr(it.toULong())} Uhr.", leise = true, klein = true) }
                }
                Knopf("Neuen Code anzeigen", art = Knopfart.ZWEIT) { bereich.launch { modell.qrErzeugen() } }
            }
        }
    }
}

/** By username (port of KontaktName.svelte). */
@Composable
fun KontaktNameAnsicht(app: AppModell, k: Klient) {
    val modell = remember(k) { KontaktHinzufuegen(k) }
    val bereich = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Per Benutzername")
        Blatt(Modifier.testTag("kontakt-name")) {
            Titel("Per Benutzername")
            Fliesstext("Gib den genauen Benutzernamen ein. Es gibt keine Suche – dein Kontakt bekommt eine Anfrage und kann sie annehmen oder ablehnen.")
            Feld("Benutzername", name, { name = it.take(32) }, tastatur = KeyboardType.Ascii, tag = "kontakt-benutzername")
            Knopf(
                if (modell.laeuft) "Wird gesendet …" else "Anfrage senden", Modifier.testTag("anfrage-senden"),
                aktiv = name.isNotBlank(), laeuft = modell.laeuft,
            ) { bereich.launch { modell.perName(name) } }
            modell.meldung?.let { Fliesstext(it, farbe = Farbe.gut) }
            Fehlerzeile(modell.fehler)
        }
    }
}

/** By contact code (port of KontaktCode.svelte). */
@Composable
fun KontaktCodeAnsicht(app: AppModell, k: Klient, vorgabe: String = "") {
    val modell = remember(k, vorgabe) { KontaktHinzufuegen(k) }
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    var eingabe by remember(vorgabe) { mutableStateOf(vorgabe) }
    var kopiert by remember { mutableStateOf<String?>(null) }
    /** The last action was creating a code: its error belongs in the lower card. */
    var erstellt by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Per Einladungscode")
        Blatt(Modifier.testTag("kontakt-code")) {
            Titel("Per Einladungscode")
            Fliesstext("Ein Kontaktcode gilt 24 Stunden und nur einmal. Wer ihn einlöst, wird auf beiden Seiten als Kontakt eingetragen.")
            Karte {
                Kartentitel("Code einlösen")
                Feld(
                    "Kontaktcode", eingabe, { eingabe = it },
                    platzhalter = "xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx", tastatur = KeyboardType.Ascii, tag = "kontaktcode",
                )
                Knopf(
                    if (modell.laeuft) "Wird eingelöst …" else "Einlösen", Modifier.testTag("einloesen"),
                    aktiv = eingabe.isNotEmpty(), laeuft = modell.laeuft,
                ) {
                    erstellt = false
                    bereich.launch { modell.codeEinloesen(eingabe) }
                }
                KontaktScanner(modell)
                if (!erstellt) {
                    Meldungszeile(modell.meldung)
                    Fehlerzeile(modell.fehler)
                }
            }
            Karte {
                Kartentitel("Eigenen Code erstellen")
                Fliesstext("Schick den Code oder Link an die Person, die du hinzufügen möchtest.", klein = true)
                val code = modell.code
                val link = modell.codeLink
                if (code != null && link != null) {
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                        QrCodeBild(link, "QR-Code des Kontakt-Links")
                    }
                    SelectionContainer {
                        Text(
                            code, style = Schrift.text.copy(fontFamily = FontFamily.Monospace), color = Farbe.text,
                            modifier = Modifier.semantics { contentDescription = "Kontaktcode" }.testTag("eigener-kontaktcode"),
                        )
                    }
                    modell.codeGueltigBisMs?.let { Fliesstext("Gültig bis ${Zeit.wochentagUhr(it.toULong())} Uhr.", leise = true, klein = true) }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                        Knopf("Code kopieren", art = Knopfart.ZWEIT, breit = false) {
                            kopieren(c, code)
                            kopiert = "Code kopiert."
                        }
                        Knopf("Teilen", art = Knopfart.ZWEIT, breit = false) { teilen(c, "Mein Kontaktcode: $code\n$link") }
                    }
                    kopiert?.let { Fliesstext(it, klein = true, farbe = Farbe.gut) }
                }
                Knopf(
                    when {
                        modell.laeuft -> "Wird erstellt …"
                        code == null -> "Code erstellen"
                        else -> "Neuen Code erstellen"
                    },
                    Modifier.testTag("code-erstellen"),
                    art = Knopfart.ZWEIT, aktiv = !modell.laeuft,
                ) {
                    erstellt = true
                    bereich.launch { modell.codeErstellen() }
                }
                if (erstellt) Fehlerzeile(modell.fehler)
            }
        }
    }
}

/** Incoming requests (port of Anfragen.svelte). */
@Composable
fun AnfragenAnsicht(app: AppModell, k: Klient) {
    val liste = remember(k) { KontakteModell(k) }
    val modell = remember(k) { KontaktHinzufuegen(k) }
    val bereich = rememberCoroutineScope()
    LaunchedEffect(liste, app.kontakteStand) { liste.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Kontaktanfragen")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("anfragen-liste")) {
                Titel("Kontaktanfragen")
                Fliesstext("Diese Personen möchten mit dir schreiben. Wer abgelehnt wird, erfährt davon nichts.")
                modell.meldung?.let { Fliesstext(it, farbe = Farbe.gut) }
                Fehlerzeile(modell.fehler)
                if (!liste.geladen) {
                    Geruest(Geruestart.KARTEN, anzahl = 2)
                } else if (liste.anfragen.isEmpty()) {
                    Karte { Fliesstext("Keine offenen Anfragen.", leise = true) }
                }
                liste.anfragen.forEach { a ->
                    Karte {
                        Kartentitel(a.name)
                        Fliesstext("Eingegangen am ${Zeit.tagMonat(a.eingegangenMs)}", leise = true, klein = true)
                        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                            Knopf("Annehmen", Modifier.weight(1f), aktiv = !modell.laeuft) {
                                bereich.launch {
                                    modell.annehmen(a)
                                    liste.laden()
                                }
                            }
                            Knopf("Ablehnen", Modifier.weight(1f), Knopfart.ZWEIT, aktiv = !modell.laeuft) {
                                bereich.launch {
                                    modell.ablehnen(a)
                                    liste.laden()
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

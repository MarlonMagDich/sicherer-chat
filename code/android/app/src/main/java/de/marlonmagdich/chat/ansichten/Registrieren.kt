package de.marlonmagdich.chat.ansichten

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import de.marlonmagdich.chat.dienste.Zwischenablage
import de.marlonmagdich.chat.gestaltung.Abschnitt
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Registrierung
import de.marlonmagdich.chat.logik.Ton
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.klient.Vorschlag
import uniffi.klient.torTexte

/** Colour of an info line. */
@Composable
fun Ton.farbe(): Color = when (this) {
    Ton.LEISE -> Farbe.leise
    Ton.GUT -> Farbe.gut
    Ton.SCHLECHT -> Farbe.gefahr
}

/** Checkbox row with the whole line as touch target. */
@Composable
fun Haken(text: String, an: Boolean, tag: String? = null, onAendern: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth()
            .toggleable(value = an, role = Role.Checkbox, onValueChange = onAendern)
            .then(if (tag != null) Modifier.testTag(tag) else Modifier)
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        Checkbox(
            checked = an,
            onCheckedChange = null,
            colors = CheckboxDefaults.colors(checkedColor = Farbe.akzent, checkmarkColor = Farbe.knopfText, uncheckedColor = Farbe.feldRand),
        )
        Text(text, style = Schrift.text, color = Farbe.text)
    }
}

/** Account creation in guided steps (BA-16 content). */
@Composable
fun RegistrierenAnsicht(app: AppModell, modell: Registrierung) {
    Blatt {
        Titel("Konto erstellen")
        when (modell.schritt) {
            Registrierung.Schritt.FRAGE -> Frage(app, modell)
            Registrierung.Schritt.HINWEISE -> Hinweise(modell)
            Registrierung.Schritt.FORMULAR -> Formular(modell)
            Registrierung.Schritt.ABFRAGE -> AbfrageSchritt(app, modell)
        }
    }
}

@Composable
private fun Frage(app: AppModell, modell: Registrierung) {
    var fragt by remember { mutableStateOf(false) }
    val erlaubnis = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        fragt = false
        modell.schritt = Registrierung.Schritt.HINWEISE
    }
    Abschnitt("Möchtest du Benachrichtigungen?")
    Fliesstext("Bei einer neuen Nachricht zeigt dein Gerät nur „Neue Nachricht“ – ohne Absender und ohne Inhalt. Du kannst das später in den Android-Einstellungen ändern.")
    Fliesstext("Benachrichtigungen laufen über Google. Google sieht, dass und wann dein Gerät eine Benachrichtigung bekommt – nicht von wem und nicht den Inhalt.", leise = true, klein = true)
    Fliesstext(remember { torTexte().pushHinweis }, leise = true, klein = true)
    Fliesstext("Ohne Benachrichtigungen holt der Chat neue Nachrichten nur ab, solange er geöffnet ist – du erfährst dann erst beim nächsten Öffnen davon.")
    Knopf("Ja, benachrichtigen", Modifier.testTag("benachrichtigen-ja"), aktiv = !fragt) {
        if (Build.VERSION.SDK_INT >= 33) {
            fragt = true
            erlaubnis.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            modell.schritt = Registrierung.Schritt.HINWEISE
        }
    }
    Knopf("Nein, danke", Modifier.testTag("benachrichtigen-nein"), Knopfart.ZWEIT, aktiv = !fragt) { modell.schritt = Registrierung.Schritt.HINWEISE }
    Knopf("Zurück", art = Knopfart.ZWEIT) { app.zu(AppModell.Phase.Willkommen) }
}

@Composable
private fun Hinweise(modell: Registrierung) {
    Abschnitt("Gut zu wissen")
    Punkt("Nur auf diesem Gerät.", "Konto, Kontakte und Nachrichten liegen verschlüsselt auf diesem Telefon – nicht in der Google-Cloud und nicht im Backup. Löschst du die App, sind sie hier weg.")
    Punkt("Neues Handy?", "Verbinde es mit deinem Konto: auf dem alten Gerät unter Einstellungen → Geräte → „Gerät hinzufügen“, auf dem neuen „Mit bestehendem Konto verbinden“.")
    Punkt("Mehrere Geräte.", "Auf dieselbe Weise nutzt du den Chat gleichzeitig auf Handy und Tablet.")
    TorHinweis()
    Punkt("Verschlüsselt auf dem Gerät.", "Was auf deinem Gerät gespeichert ist, ist mit AES-256 verschlüsselt; den Schlüssel leitet Argon2id aus deiner Passphrase ab. Symmetrische Verschlüsselung mit 256 Bit gilt nach heutigem Stand auch gegen Quantencomputer als sicher – so gut wie deine Passphrase und wie sicher du sie aufbewahrst.")
    Knopf("Verstanden, weiter", Modifier.testTag("hinweise-weiter")) { modell.schritt = Registrierung.Schritt.FORMULAR }
    Knopf("Zurück", art = Knopfart.ZWEIT) { modell.schritt = Registrierung.Schritt.FRAGE }
}

@Composable
private fun Formular(modell: Registrierung) {
    Fliesstext("Kein Telefon, keine E-Mail: nur ein Benutzername und eine Passphrase, die dieses Gerät schützt.", leise = true)
    Feld(
        "Einladungscode", modell.einladung, modell::einladungSetzen,
        info = "Den Code bekommst du von jemandem, der den Chat schon nutzt.",
        platzhalter = "xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx",
        tastatur = KeyboardType.Ascii, tag = "einladung",
    )
    val (info, ton) = modell.nameInfo
    Feld(
        "Benutzername", modell.name, modell::nameSetzen,
        info = info, infoFarbe = ton.farbe(),
        ungueltig = modell.namePruefung == Registrierung.NamePruefung.Ungueltig || modell.namePruefung == Registrierung.NamePruefung.Vergeben,
        tastatur = KeyboardType.Ascii, tag = "benutzername",
    )
    Fliesstext("Am besten nicht deinen Klarnamen verwenden.", Modifier.testTag("klarnamen-hinweis"), leise = true)
    PassphraseKarte(modell.vorschlag) { modell.neuerVorschlag() }
    Column(
        Modifier.fillMaxWidth()
            .border(1.dp, Farbe.gefahr, formFeld)
            .padding(horizontal = 14.4.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = Farbe.gefahr)) { append("Passphrase vergessen = Konto und Verlauf weg. ") }
                append("Die Passphrase verlässt nie dieses Gerät. Niemand kann sie zurücksetzen – auch wir nicht.")
            },
            style = Schrift.text, color = Farbe.text,
        )
        Haken("Verstanden, ich bewahre die Passphrase sicher auf.", modell.verstanden, "verstanden") { modell.verstanden = it }
    }
    AufbewahrungsHinweis()
    // AE-20: back on the form with an error (e.g. wrong recall answer) → scroll to the error.
    val fehlerSicht = remember { BringIntoViewRequester() }
    Box(Modifier.fillMaxWidth().bringIntoViewRequester(fehlerSicht).testTag("formular-fehler")) { Fehlerzeile(modell.fehler) }
    LaunchedEffect(modell.fehler) {
        if (!modell.fehler.isNullOrEmpty()) {
            delay(350)
            fehlerSicht.bringIntoView()
        }
    }
    Knopf("Weiter", Modifier.testTag("weiter"), aktiv = modell.weiterMoeglich) { modell.zurAbfrage() }
    Knopf("Zurück", art = Knopfart.ZWEIT) { modell.schritt = Registrierung.Schritt.HINWEISE }
}

@Composable
private fun AbfrageSchritt(app: AppModell, modell: Registrierung) {
    val bereich = rememberCoroutineScope()
    val uri = LocalUriHandler.current
    Abschnitt("Hast du sie gespeichert?")
    Fliesstext("Beantworte die Fragen mit deiner gespeicherten Passphrase.")
    modell.abfrage?.fragen?.forEach { f ->
        Feld(
            f.text, modell.antworten[f.id] ?: "", { modell.antworten[f.id] = it },
            geheim = true,
            tastatur = if (f.id < 0) KeyboardType.Number else KeyboardType.Password,
            tag = if (f.id < 0) "antwort-zahl" else "antwort-${f.id}",
        )
    }
    Fehlerzeile(modell.fehler)
    Text(
        buildAnnotatedString {
            append("Mit dem Erstellen des Kontos stimmst du den ")
            withLink(LinkAnnotation.Url(Adressen.NUTZUNGSBEDINGUNGEN, TextLinkStyles(SpanStyle(color = Farbe.text, textDecoration = TextDecoration.Underline)))) {
                append("Nutzungsbedingungen")
            }
            append(" zu. Anstößige oder rechtswidrige Inhalte dulden wir nicht.")
        },
        style = Schrift.info, color = Farbe.leise, modifier = Modifier.testTag("zustimmung"),
    )
    Knopf(
        if (modell.laeuft) "Konto wird erstellt …" else "Prüfen und Konto erstellen",
        Modifier.testTag("erstellen"),
        aktiv = modell.abfrageVollstaendig, laeuft = modell.laeuft,
    ) {
        bereich.launch { if (modell.pruefenUndErstellen()) app.entsperrt() }
    }
    Knopf("Passphrase noch einmal zeigen", art = Knopfart.ZWEIT) { modell.zurueckZumFormular() }
}

/** The generated passphrase: 12 numbered words + the highlighted number. */
@Composable
fun PassphraseKarte(
    vorschlag: Vorschlag,
    titel: String = "Deine Passphrase",
    neuText: String = "Neuer Vorschlag",
    alsKarte: Boolean = true,
    neu: (() -> Unit)? = null,
) {
    val c = LocalContext.current
    var kopiert by remember(vorschlag) { mutableStateOf(false) }
    // In passphrase order; words numbered 1–12 (as asked in the recall check), the number at
    // its random position, highlighted.
    val teile = remember(vorschlag) {
        var n = 0
        var zahlGesehen = false
        vorschlag.text.split(" ").map { t ->
            if (!zahlGesehen && t == vorschlag.zahl) {
                zahlGesehen = true
                t to null
            } else {
                n += 1
                t to n
            }
        }
    }
    val inhalt: @Composable ColumnScope.() -> Unit = {
        Text(titel, style = Schrift.knopf, color = Farbe.text)
        Fliesstext("Zufällig erzeugt: 12 Wörter und eine Zahl. Schreib sie genau so auf – mit Leerzeichen und in dieser Reihenfolge – auf Papier oder in einen Passwortmanager.", leise = true, klein = true)
        FlowRow(
            Modifier.fillMaxWidth().testTag("passphrase").semantics(mergeDescendants = true) { contentDescription = vorschlag.text },
            horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.M.dp),
            verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.XS.dp),
        ) {
            teile.forEach { (text, nummer) ->
                Row(Modifier.width(130.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (nummer != null) {
                        Text("$nummer.", style = Schrift.info, color = Farbe.leise)
                        Text(text, style = Schrift.text.copy(fontFamily = FontFamily.Monospace), color = Farbe.text)
                    } else {
                        Text("Zahl", style = Schrift.info, color = Farbe.leise)
                        Text(
                            text,
                            style = Schrift.text.copy(fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold),
                            color = Farbe.text,
                            modifier = Modifier.background(Farbe.akzent.copy(alpha = 0.15f), RoundedCornerShape(4.dp)).padding(horizontal = 6.dp),
                        )
                    }
                }
            }
        }
        // Not selectable: the system copy menu would put it on the clipboard without expiry (D-35).
        Text(vorschlag.text, style = Schrift.text.copy(fontFamily = FontFamily.Monospace), color = Farbe.text, modifier = Modifier.padding(top = Tokens.Abstand.XS.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
            Knopf("Kopieren", Modifier.testTag("passphrase-kopieren"), Knopfart.ZWEIT, breit = false) {
                Zwischenablage.geheimKopieren(c, vorschlag.text)
                kopiert = true
            }
            if (neu != null) {
                Knopf(neuText, Modifier.testTag("passphrase-erzeugen"), Knopfart.ZWEIT, breit = false) {
                    kopiert = false
                    neu()
                }
            }
        }
        if (kopiert) Text("✓ Kopiert.", style = Schrift.info, color = Farbe.gut, modifier = Modifier.testTag("passphrase-kopiert"))
        Fliesstext("Wird nach 60 Sekunden aus der Zwischenablage gelöscht.", leise = true, klein = true)
    }
    // Inside a settings card: no card in a card.
    if (alsKarte) {
        Karte(inhalt = inhalt)
    } else {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), content = inhalt)
    }
}

/**
 * How to keep the passphrase (admin: „einfach irgendwo zb auf whatsapp aber ohne kommentar
 * speichern“) incl. the backup warning.
 */
@Composable
fun AufbewahrungsHinweis() {
    Karte {
        Text("So bewahrst du sie auf", style = Schrift.kartentitel, color = Farbe.text)
        Fliesstext("Am besten auf Papier an einem sicheren Ort oder in einem Passwortmanager.", klein = true)
        Fliesstext("Es reicht auch, sie einfach irgendwo zu speichern, z. B. als Nachricht an dich selbst bei WhatsApp – aber ohne Kommentar, damit niemand erkennt, wofür sie gut ist.", klein = true)
        Fliesstext("Achtung: Solche Chats und Notizen landen oft in Backups (Google Drive, iCloud). Wer an dein Backup kommt, findet dort auch die Passphrase. Allein reicht sie aber nicht: Deine Chats liegen nur auf deinem Gerät und nicht im Backup – wer die Passphrase hat, braucht zusätzlich dein Gerät.", leise = true, klein = true)
    }
}

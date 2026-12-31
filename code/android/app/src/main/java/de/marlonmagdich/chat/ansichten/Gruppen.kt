package de.marlonmagdich.chat.ansichten

import de.marlonmagdich.chat.logik.MitgliedModell
import de.marlonmagdich.chat.logik.Mitgliedsaktion
import de.marlonmagdich.chat.gestaltung.Meldungszeile
import androidx.compose.material3.AlertDialog
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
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
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.GruppeModell
import de.marlonmagdich.chat.logik.GruppeWahl
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.launch
import uniffi.klient.Geraetestufe
import uniffi.klient.GruppeAnsicht
import uniffi.klient.Klient
import uniffi.klient.Kontaktzustand
import uniffi.klient.MitgliedAnsicht

/** Group info (port of Gruppe.svelte): members with device type, admin actions, report, leave. */
@Composable
fun GruppeInfoAnsicht(app: AppModell, k: Klient, gruppe: String) {
    val modell = remember(k, gruppe) { GruppeModell(k, gruppe) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var umbenennen by remember { mutableStateOf(false) }
    var neuerName by remember { mutableStateOf("") }
    var verlassenFragen by remember { mutableStateOf(false) }
    var offenesMitglied by remember { mutableStateOf<String?>(null) }
    var kontaktMitglied by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(modell, app.kontakteStand) { modell.laden() }
    kontaktMitglied?.let { MitgliedDialog(app, k, gruppe, it) { kontaktMitglied = null } }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile(modell.gruppe?.name ?: "Gruppe")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("gruppe-info")) {
                Titel(modell.gruppe?.name ?: "Gruppe")
                if (modell.gruppe == null && modell.fehler == null) Geruest(Geruestart.KARTEN)
                modell.gruppe?.let { g ->
                    if (g.verlassen) {
                        Karte {
                            Kartentitel("Du bist nicht mehr in dieser Gruppe")
                            Fliesstext("Du bekommst keine neuen Nachrichten mehr. Du kannst die Gruppe von diesem Gerät löschen.")
                            Knopf("Gruppe löschen", art = Knopfart.GEFAHR) {
                                bereich.launch { if (modell.aktion { kl, id -> kl.gruppeEntfernen(id) }) nav.wurzel() }
                            }
                        }
                    }
                    if (g.admin && !g.verlassen) {
                        Karte {
                            if (umbenennen) {
                                Feld("Neuer Gruppenname", neuerName, { neuerName = it.take(Texte.MAX_GRUPPENNAME) }, tag = "gruppenname-neu")
                                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                                    Knopf("Speichern", Modifier.weight(1f), aktiv = neuerName.isNotBlank()) {
                                        bereich.launch {
                                            val n = neuerName.trim()
                                            if (modell.aktion { kl, id -> kl.gruppeUmbenennen(id, n) }) umbenennen = false
                                        }
                                    }
                                    Knopf("Abbrechen", Modifier.weight(1f), Knopfart.ZWEIT) { umbenennen = false }
                                }
                            } else {
                                Knopf("Umbenennen", art = Knopfart.ZWEIT) {
                                    neuerName = g.name
                                    umbenennen = true
                                }
                                Knopf("Mitglieder hinzufügen", art = Knopfart.ZWEIT, aktiv = g.mitglieder.size < Texte.MAX_MITGLIEDER) {
                                    nav.zu(Ziel.MitgliederHinzufuegen(g.gruppe))
                                }
                            }
                        }
                    }
                    if (!g.verlassen) {
                        StummKarte(k, g.gruppe, app.kontakteStand, gruppenchat = true)
                        QuittungKarte(app, k, g.gruppe, gruppenchat = true)
                    }
                    Abschnitt(modell.mitgliederTitel)
                    Column {
                        g.mitglieder.forEach { m ->
                            Mitglied(k, m, g, offenesMitglied == m.identitaet, modell.laeuft, {
                                offenesMitglied = if (offenesMitglied == m.identitaet) null else m.identitaet
                            }, { kontaktMitglied = m.identitaet }) { arbeit -> bereich.launch { modell.aktion(arbeit) } }
                            HorizontalDivider(color = Farbe.rand)
                        }
                    }
                    Karte {
                        Kartentitel("Melden")
                        Fliesstext("Schicke ausgewählte Nachrichten dieser Gruppe verschlüsselt an den Betreiber, etwa bei Spam oder Belästigung.", klein = true)
                        Knopf("Gruppe melden", art = Knopfart.ZWEIT) { nav.zu(Ziel.Melden(g.gruppe)) }
                    }
                    if (!g.verlassen) {
                        Knopf("Gruppe verlassen", Modifier.testTag("gruppe-verlassen"), Knopfart.GEFAHR) { verlassenFragen = true }
                    }
                }
                if (modell.laeuft) Fliesstext("Bitte warten …", leise = true)
                Fehlerzeile(modell.fehler)
            }
        }
    }
    if (verlassenFragen) {
        Rueckfrage(
            "Willst du die Gruppe wirklich verlassen? Du bekommst danach keine Nachrichten mehr.",
            text = if (modell.einzigerAdmin) "Du bist der einzige Admin. Ernenne zuerst ein anderes Mitglied zum Admin." else null,
            bestaetigen = if (modell.einzigerAdmin) null else "Gruppe verlassen",
            onSchliessen = { verlassenFragen = false },
        ) {
            bereich.launch { modell.aktion { kl, id -> kl.gruppeVerlassen(id) } }
        }
    }
}

@Composable
private fun Mitglied(
    k: Klient,
    m: MitgliedAnsicht,
    g: GruppeAnsicht,
    offen: Boolean,
    laeuft: Boolean,
    umschalten: () -> Unit,
    antippen: () -> Unit,
    aktion: (suspend (Klient, String) -> Unit) -> Unit,
) {
    // The whole row offers the contact action (AE-28); „Ändern“ keeps its own touch area.
    val angebot = Mitgliedsaktion.von(m.stand)
    val zeile = if (angebot == null) Modifier else {
        Modifier.clickable(onClickLabel = angebot.text, onClick = antippen).testTag("mitglied-${m.name}")
    }
    Column(zeile.fillMaxWidth().heightIn(min = 48.dp).padding(vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (m.eigen) "${m.name} (du)" else m.name,
                style = Schrift.text.copy(fontWeight = FontWeight.SemiBold), color = Farbe.text, modifier = Modifier.weight(1f),
            )
            if (g.admin && !g.verlassen && !m.eigen) TextKnopf("Ändern", onClick = umschalten)
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (m.admin) Marke("Admin")
            if (!m.eigen && m.marke.isNotEmpty()) Marke(m.marke)
            m.warnung?.let { Marke(it, Markenton.GEFAHR) }
            if (!m.eigen) MitgliedStufe(k, m.name, m.identitaet)
        }
        if (offen) {
            Knopf(if (m.admin) "Admin-Rolle entziehen" else "Zum Admin machen", art = Knopfart.ZWEIT, aktiv = !laeuft) {
                aktion { kl, id -> kl.gruppeAdminSetzen(id, m.identitaet, !m.admin) }
            }
            Knopf("Aus der Gruppe entfernen", art = Knopfart.GEFAHR, aktiv = !laeuft) {
                aktion { kl, id -> kl.gruppeMitgliedEntfernen(id, m.identitaet) }
            }
        }
    }
}

/**
 * A group member as a possible contact (AE-28): one dialog for the member list and the sender
 * name. Offers what the member's state allows and stays open with the result.
 */
@Composable
fun MitgliedDialog(app: AppModell, k: Klient, gruppe: String, identitaet: String, onSchliessen: () -> Unit) {
    val modell = remember(k, gruppe, identitaet) { MitgliedModell(k, gruppe, identitaet) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    // Also when a request of an earlier dialog has ended.
    LaunchedEffect(modell, app.kontakteStand, modell.laeuft) { modell.laden() }
    val m = modell.mitglied
    if (m == null && modell.fehler == null) return
    AlertDialog(
        onDismissRequest = onSchliessen,
        modifier = Modifier.testTag("mitglied-dialog"),
        title = { Text(m?.name ?: "Mitglied") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                m?.warnung?.let { Marke(it, Markenton.GEFAHR) }
                if (modell.warnung) Marke("Warnung", Markenton.GEFAHR)
                Fehlerzeile(modell.fehler)
                Meldungszeile(modell.meldung)
                modell.aktion?.let { a ->
                    Knopf(
                        a.text, Modifier.testTag("mitglied-aktion"),
                        aktiv = a != Mitgliedsaktion.ANGEFRAGT && !modell.laeuft, laeuft = modell.laeuft,
                    ) {
                        bereich.launch {
                            modell.ausfuehren()?.let { chat ->
                                onSchliessen()
                                nav.zu(Ziel.Chat(chat))
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextKnopf("Schließen", onClick = onSchliessen) },
        containerColor = Farbe.flaeche,
        titleContentColor = Farbe.text,
        textContentColor = Farbe.text,
    )
}

/** Device type badge of a group member (T08), loaded lazily. */
@Composable
fun MitgliedStufe(k: Klient, name: String, identitaet: String) {
    var stufe by remember(identitaet) { mutableStateOf<Geraetestufe?>(null) }
    LaunchedEffect(identitaet) { stufe = versuch { k.mitgliedGeraetestufe(name, identitaet) } }
    stufe?.let { GeraetestufeMarke(it) }
}

/** New group (port of GruppeNeu.svelte). */
@Composable
fun GruppeNeuAnsicht(app: AppModell, k: Klient) {
    GruppeWahlAnsicht(remember(k) { GruppeWahl(k) })
}

/** Adding members to an existing group. */
@Composable
fun MitgliederHinzufuegen(app: AppModell, k: Klient, gruppe: String) {
    var g by remember { mutableStateOf<GruppeAnsicht?>(null) }
    LaunchedEffect(gruppe) { g = versuch { k.gruppe(gruppe) } }
    val bestehend = g
    if (bestehend != null) {
        GruppeWahlAnsicht(remember(bestehend) { GruppeWahl(k, bestehend) })
    } else {
        Column(Modifier.fillMaxSize()) {
            Kopfzeile("Mitglieder hinzufügen")
            Blatt {
                Titel("Mitglieder hinzufügen")
                Geruest(Geruestart.ZEILEN)
            }
        }
    }
}

/** Contact selection for a new group or for adding members. */
@Composable
private fun GruppeWahlAnsicht(modell: GruppeWahl) {
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    val neu = modell.bestehend == null
    val titel = if (neu) "Neue Gruppe" else "Mitglieder hinzufügen"
    LaunchedEffect(modell) { modell.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile(titel)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("gruppe-neu")) {
                Titel(titel)
                if (neu) {
                    Feld("Gruppenname", modell.name, { modell.name = it.take(Texte.MAX_GRUPPENNAME) }, tag = "gruppenname")
                }
                Text(
                    "Kontakte auswählen (${modell.gewaehlt.size} gewählt, höchstens ${modell.frei})",
                    style = Schrift.text.copy(fontWeight = FontWeight.SemiBold), color = Farbe.text,
                )
                if (modell.kontakte.size > 6) {
                    Feld("Kontakte durchsuchen", modell.suche, { modell.suche = it }, platzhalter = "Name", tag = "gruppe-suche")
                }
                if (!modell.geladen) {
                    Geruest(Geruestart.ZEILEN)
                } else if (modell.sichtbar.isEmpty()) {
                    Fliesstext(
                        when {
                            modell.kontakte.isNotEmpty() -> "Kein Kontakt passt zur Suche."
                            !neu -> "Alle deine Kontakte sind schon in der Gruppe."
                            else -> "Noch keine Kontakte. Füge zuerst unter „Kontakte“ jemanden hinzu."
                        },
                        leise = true,
                    )
                }
                Column {
                    modell.sichtbar.forEach { kk ->
                        val gesperrt = kk.zustand == Kontaktzustand.SCHLUESSEL_GEAENDERT
                        val an = kk.gruppe in modell.gewaehlt
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = Tokens.TIPPFLAECHE.dp)
                                .toggleable(an, enabled = !gesperrt, role = Role.Checkbox) { modell.umschalten(kk) }
                                .alpha(if (gesperrt) Tokens.DECKKRAFT_INAKTIV else 1f)
                                .testTag("wahl-${kk.name}"),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                        ) {
                            Icon(
                                if (an) Icons.Filled.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
                                contentDescription = null, tint = if (an) Farbe.akzent else Farbe.leise,
                            )
                            Text(kk.name, style = Schrift.text, color = Farbe.text, modifier = Modifier.weight(1f))
                            if (gesperrt) Marke("Schlüssel geändert", Markenton.GEFAHR)
                        }
                    }
                }
                Fliesstext(
                    "Alle Mitglieder sehen die Benutzernamen der anderen. Wer nicht in deinen Kontakten ist, erscheint dort als „Gruppenmitglied“.",
                    leise = true, klein = true,
                )
                Fehlerzeile(modell.fehler)
                Knopf(
                    when {
                        modell.laeuft -> "Bitte warten …"
                        neu -> "Gruppe erstellen"
                        else -> "Hinzufügen"
                    },
                    Modifier.testTag("gruppe-erstellen"),
                    aktiv = modell.gewaehlt.isNotEmpty() && (!neu || modell.name.isNotBlank()),
                    laeuft = modell.laeuft,
                ) {
                    bereich.launch { if (modell.ausfuehren() != null) nav.zurueck() }
                }
            }
        }
    }
}

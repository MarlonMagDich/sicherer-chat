// Server error codes and their German texts – split out of api.ts (T-18).
/** German texts for the server's stable error codes (`{"fehler": code}`). */
export const FEHLERTEXTE: Record<string, string> = {
  ungueltig: "Die Anfrage war ungültig.",
  nicht_angemeldet: "Die Anmeldung ist abgelaufen. Bitte erneut entsperren.",
  nicht_gefunden: "Nicht gefunden.",
  name_vergeben: "Dieser Benutzername ist schon vergeben.",
  epoche_veraltet: "Der Chat hat sich inzwischen geändert. Bitte erneut versuchen.",
  zu_viele_anfragen: "Zu viele Anfragen. Bitte warte etwas und versuche es dann erneut.",
  zu_gross: "Die Daten sind zu groß.",
  speicher_voll: "Der Server hat gerade keinen Speicherplatz frei. Versuche es später erneut.",
  intern: "Auf dem Server ist ein Fehler aufgetreten. Bitte später erneut versuchen.",
  anmeldung_fehlgeschlagen: "Die Anmeldung am Server ist fehlgeschlagen.",
  signatur_ungueltig: "Die Anmeldung konnte nicht bestätigt werden. Bitte erneut versuchen.",
  einladung_ungueltig: "Der Einladungscode ist ungültig, abgelaufen oder schon benutzt.",
  einladungen_aufgebraucht: "Du hast schon die höchste Zahl offener Einladungen erstellt.",
  einladungen_monat: "Du hast in den letzten 30 Tagen schon die höchste Zahl an Einladungen erstellt.",
  code_ungueltig: "Der Code ist ungültig oder abgelaufen.",
  kontaktcodes_aufgebraucht: "Du hast schon zu viele offene Kontaktcodes.",
  postfach_existiert: "Dieses Postfach gibt es schon.",
  zu_viele_schluesselpakete: "Es liegen schon genug Schlüssel auf dem Server.",
  netzwerk: "Der Server ist nicht erreichbar. Bitte prüfe deine Verbindung.",
  geraet_abgelehnt: "Das Gerät konnte nicht hinzugefügt werden. Bitte starte die Kopplung neu.",
  geraete_max: "Dein Konto hat schon die höchste Zahl an Geräten.",
  attestierung_fehlt: "Neue Geräte gibt es nur noch mit der App aus dem App Store oder Google Play.",
  attestierung_ungueltig: "Dieses Gerät konnte nicht als echte App bestätigt werden. Bitte nutze die App aus dem App Store oder Google Play.",
  kanal_belegt: "Dieser Kopplungscode wurde schon benutzt. Bitte zeige auf dem neuen Gerät einen neuen Code an.",
  eigenes_geraet: "Dieses Gerät kannst du hier nicht entfernen.",
  geraet_entfernt: "Dieses Gerät wurde von einem anderen Gerät deines Kontos entfernt.",
};

export function fehlertext(code: string): string {
  return FEHLERTEXTE[code] ?? "Unbekannter Fehler. Bitte später erneut versuchen.";
}

export class ApiFehler extends Error {
  constructor(
    readonly code: string,
    readonly status: number,
    readonly detail?: string,
  ) {
    super(fehlertext(code));
    this.name = "ApiFehler";
  }
}

// Command table of the crypto worker. Holds the one device session; every method runs inside
// the worker (worker.ts) – or directly in tests after initSync.
import { Kern, Kopplung, argon2id, istAnwendung, meldungVerschliessen, selbsttest } from "./pkg/kern.js";
import type {
  Ausgang,
  Empfang,
  Geoeffnet,
  Hybrid,
  Kopplungscode,
  Mitglied,
  PostfachDaten,
  Sicherheitsnummer,
  UmschlagArt,
} from "./typen";

/**
 * Command table bound to its own device session. The worker uses one table (`befehle`);
 * tests create one per simulated client.
 */
export function befehleErstellen() {
  let sitzung: Kern | undefined;
  let kopplung: Kopplung | undefined;

  function k(): Kern {
    if (!sitzung) throw new Error("keine Sitzung");
    return sitzung;
  }

  function setzen(neu: Kern): void {
    sitzung?.free();
    sitzung = neu;
  }

  return {
    selbsttest: (): string => selbsttest(),
    argon2id: (passwort: Uint8Array, salz: Uint8Array, speicherKib: number, durchlaeufe: number): Uint8Array =>
      argon2id(passwort, salz, speicherKib, durchlaeufe),
    /** Whether the bytes are an MLS application message (ephemeral relay path, AE-23). */
    istAnwendung: (nachricht: Uint8Array): boolean => istAnwendung(nachricht),
    /** Report sealed to the operator's report key (BA-14). */
    meldungVerschliessen: (betreiber: Uint8Array, nutzlast: Uint8Array): Uint8Array =>
      meldungVerschliessen(betreiber, nutzlast),
    neu: (name: string): void => setzen(Kern.neu(name)),
    laden: (zustand: Uint8Array): void => setzen(Kern.laden(zustand)),
    /** New device: starts a link (ephemeral X-Wing key + device key); QR payload and channel. */
    kopplungStarten: (): Kopplungscode => {
      kopplung?.free();
      kopplung = Kopplung.neu();
      return kopplung.code() as Kopplungscode;
    },
    /** New device: opens the package, becomes the session; returns the sync snapshot. */
    kopplungAbschliessen: (umschlag: Uint8Array): Uint8Array => {
      if (!kopplung) throw new Error("keine Kopplung");
      try {
        const daten = kopplung.abschliessen(umschlag);
        setzen(Kern.ausKopplung(kopplung));
        return daten;
      } finally {
        kopplung.free();
        kopplung = undefined;
      }
    },
    /** Existing device: answers a linking QR code with a sealed package. */
    kopplungVerschliessen: (code: Uint8Array, daten: Uint8Array): Uint8Array => k().kopplungVerschliessen(code, daten),
    schliessen: (): void => {
      sitzung?.free();
      sitzung = undefined;
    },
    exportieren: (): Uint8Array => k().exportieren(),
    benutzername: (): string => k().benutzername(),
    geraetId: (): Uint8Array => k().geraetId(),
    identitaet: (): Uint8Array => k().identitaet(),
    postfachausweis: (): Uint8Array => k().postfachausweis(),
    serverschluessel: (): Hybrid => k().serverschluessel() as Hybrid,
    registrierungSignieren: (herausforderung: Uint8Array, postfach: Uint8Array, credential: Uint8Array): Hybrid =>
      k().registrierungSignieren(herausforderung, postfach, credential) as Hybrid,
    anmeldungSignieren: (herausforderung: Uint8Array): Hybrid => k().anmeldungSignieren(herausforderung) as Hybrid,
    geraetSignieren: (herausforderung: Uint8Array, postfach: Uint8Array, credential: Uint8Array, ticket: Uint8Array): Hybrid =>
      k().geraetSignieren(herausforderung, postfach, credential, ticket) as Hybrid,
    schluesselpakete: (anzahl: number): Uint8Array[] => k().schluesselpakete(anzahl) as Uint8Array[],
    letzteZuflucht: (): Uint8Array => k().letzteZuflucht(),
    gruppen: (): Uint8Array[] => k().gruppen() as Uint8Array[],
    gruppeErstellen: (): Uint8Array => k().gruppeErstellen(),
    gruppeErstellenMitName: (name: string): Uint8Array => k().gruppeErstellenMitName(name),
    gruppenname: (gruppe: Uint8Array): string | undefined => k().gruppenname(gruppe) ?? undefined,
    infoSetzen: (gruppe: Uint8Array, name: string, adminLeaves: number[]): Ausgang =>
      k().infoSetzen(gruppe, name, Uint32Array.from(adminLeaves)) as Ausgang,
    verlassen: (gruppe: Uint8Array): Uint8Array[] => k().verlassen(gruppe) as Uint8Array[],
    vorschlaegeFestschreiben: (gruppe: Uint8Array): Ausgang | null =>
      (k().vorschlaegeFestschreiben(gruppe) as Ausgang | null) ?? null,
    beitreten: (welcome: Uint8Array): Uint8Array => k().beitreten(welcome),
    /** Joined group id and the leaf index of the member who created the Welcome (PA-04). */
    beitretenMitAbsender: (welcome: Uint8Array): { gruppe: Uint8Array; absender: number } =>
      k().beitretenMitAbsender(welcome) as { gruppe: Uint8Array; absender: number },
    hinzufuegen: (gruppe: Uint8Array, pakete: Uint8Array[]): Ausgang => k().hinzufuegen(gruppe, pakete) as Ausgang,
    entfernen: (gruppe: Uint8Array, leaves: number[]): Ausgang =>
      k().entfernen(gruppe, Uint32Array.from(leaves)) as Ausgang,
    aktualisieren: (gruppe: Uint8Array): Ausgang => k().aktualisieren(gruppe) as Ausgang,
    bestaetigt: (gruppe: Uint8Array): void => k().bestaetigt(gruppe),
    verworfen: (gruppe: Uint8Array): void => k().verworfen(gruppe),
    epoche: (gruppe: Uint8Array): number => k().epoche(gruppe),
    senden: (gruppe: Uint8Array, daten: Uint8Array): Uint8Array => k().senden(gruppe, daten),
    /** `istCommit`: the server's commit flag of the item (must match the content, PA-03). */
    empfangen: (gruppe: Uint8Array, nachricht: Uint8Array, istCommit: boolean): Empfang =>
      k().empfangen(gruppe, nachricht, istCommit) as Empfang,
    mitglieder: (gruppe: Uint8Array): Mitglied[] => k().mitglieder(gruppe) as Mitglied[],
    postfach: (gruppe: Uint8Array): PostfachDaten => k().postfach(gruppe) as PostfachDaten,
    verschliessen: (ausweis: Uint8Array, identitaet: Uint8Array, art: UmschlagArt, nutzlast: Uint8Array): Uint8Array =>
      k().verschliessen(ausweis, identitaet, art, nutzlast),
    ausweisGeraet: (ausweis: Uint8Array): Uint8Array => k().ausweisGeraet(ausweis),
    ausweisVon: (ausweis: Uint8Array, identitaet: Uint8Array): boolean => k().ausweisVon(ausweis, identitaet),
    oeffnen: (umschlag: Uint8Array): Geoeffnet => k().oeffnen(umschlag) as Geoeffnet,
    sicherheitsnummer: (fremd: Uint8Array): Sicherheitsnummer => k().sicherheitsnummer(fremd) as Sicherheitsnummer,
    gruppeLoeschen: (gruppe: Uint8Array): void => k().gruppeLoeschen(gruppe),
    paketInfo: (paket: Uint8Array): Mitglied => k().paketInfo(paket) as Mitglied,
  };
}

export const befehle = befehleErstellen();

export type Befehle = typeof befehle;
export type Befehl = keyof Befehle;

export interface Anfrage {
  nr: number;
  befehl: Befehl;
  args: unknown[];
}

export type Antwort = { nr: number; ergebnis: unknown } | { nr: number; fehler: string };

/** Runs one request; errors become `{ fehler }` (message only, never secrets). */
export function bearbeiten(a: Anfrage): Antwort {
  try {
    const f = befehle[a.befehl] as (...args: unknown[]) => unknown;
    if (typeof f !== "function") throw new Error(`unbekannter Befehl ${String(a.befehl)}`);
    return { nr: a.nr, ergebnis: f(...a.args) };
  } catch (e) {
    return { nr: a.nr, fehler: e instanceof Error ? e.message : String(e) };
  }
}

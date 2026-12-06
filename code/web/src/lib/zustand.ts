// App state and router. Views: start (no account on this device), registration, locked,
// unlocked (overview, settings). Locking terminates the crypto worker and drops every
// decrypted value (see Konto.sperren); views holding plaintext unmount on the switch.
import { get, writable, type Readable, type Writable } from "svelte/store";
import type { Konto } from "./konto";
import { Inaktivitaet } from "./sperre";

export type Ansicht = "laden" | "start" | "registrieren" | "koppeln" | "gesperrt" | "uebersicht" | "kontakte" | "einstellungen";

export const ENTSPERRT: readonly Ansicht[] = ["uebersicht", "kontakte", "einstellungen"];

export interface AppZustand {
  ansicht: Readable<Ansicht>;
  /** Username while unlocked, else undefined. */
  name: Readable<string | undefined>;
  /** Invite code from a `#einladung=…` link, for the registration form. */
  einladung: Readable<string>;
  /** Contact invite code from a `#kontakt=…` link, redeemed after unlock. */
  kontaktcode: Writable<string>;
  starten(hash?: string): Promise<void>;
  zeigen(a: "start" | "registrieren" | "koppeln" | "uebersicht" | "kontakte" | "einstellungen"): void;
  entsperrt(): void;
  sperren(): void;
  sperrzeit(minuten: number): void;
  /** After account deletion or local reset. */
  zurueckgesetzt(): void;
}

/** Reads `#einladung=<code>` from a location hash. */
export function einladungAusHash(hash: string, schluessel = "einladung"): string {
  const m = new RegExp(`(?:^#|&)${schluessel}=([^&]+)`).exec(hash);
  return m?.[1] ? decodeURIComponent(m[1]) : "";
}

export function zustandErstellen(konto: Konto, ziel?: EventTarget): AppZustand {
  const ansicht = writable<Ansicht>("laden");
  const name = writable<string | undefined>(undefined);
  const einladung = writable("");
  const kontaktcode = writable("");
  const sperre = new Inaktivitaet(15, () => sperren(), ziel);

  function sperren(): void {
    sperre.stoppen();
    konto.sperren();
    name.set(undefined);
    ansicht.set("gesperrt");
  }

  return {
    ansicht,
    name,
    einladung,
    kontaktcode,
    async starten(hash = "") {
      kontaktcode.set(einladungAusHash(hash, "kontakt"));
      const code = einladungAusHash(hash);
      einladung.set(code);
      const vorhanden = await konto.eingerichtet();
      ansicht.set(vorhanden ? "gesperrt" : code ? "registrieren" : "start");
    },
    zeigen(a) {
      const offen = konto.offen;
      if (ENTSPERRT.includes(a) !== offen) return; // no unlocked views while locked and vice versa
      ansicht.set(a);
    },
    entsperrt() {
      if (!konto.offen || !konto.daten) return;
      name.set(konto.daten.name);
      einladung.set("");
      sperre.setzen(konto.daten.einstellungen.sperrMinuten);
      sperre.starten();
      konto.verbindungStarten();
      ansicht.set(get(kontaktcode) ? "kontakte" : "uebersicht");
    },
    sperren,
    sperrzeit(minuten) {
      sperre.setzen(minuten);
    },
    zurueckgesetzt() {
      sperre.stoppen();
      name.set(undefined);
      if (get(ansicht) !== "start") ansicht.set("start");
    },
  };
}

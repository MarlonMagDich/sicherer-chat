// Sync items between the own devices (BA-09, R-11). Every device keeps the same map of items;
// changes travel end to end through the „Konto-Gruppe“ (an MLS group of only the own devices,
// kontogruppe.ts) and, for a newly linked device, inside the sealed linking package.
//
// Item keys and values (`null` = deleted):
// - `kontakt:<group id>` → { name, identitaet, zustand (verifiziert | unverifiziert), weg,
//   angelegt, postfach (mailbox id) } – also the permission for an own device's Welcome to it
// - `gruppe:<group id>` → { postfach (mailbox id), angelegt }
// - `einstellungen` → { selbstloeschen } (the self-destruct default)
// - `quittungen` and `quittungen:<group id>` → { an } (read receipts, global and per chat; `null`
//   per chat = follow the global switch)
// - `geraet:<MLS device id>` → { name } (device names; the server knows none)
// Conflict rule: last writer wins per item – later `z` (ms), then the larger device id `g`.
// Group membership itself needs no item: all own devices are leaves of every group.
import type { Gruppenpostfach, Kontakt, Kontaktzustand, Weg } from "./kontakte";
import { quittungsWertLesen } from "./quittungen";
import { regelGueltig, type Regel } from "./selbstloeschen";

export interface Eintrag {
  /** Key. */
  s: string;
  /** Time of the change (ms). */
  z: number;
  /** MLS device id of the writer (base64url). */
  g: string;
  /** Value; `null` = deleted. */
  w: unknown;
}

export interface KontaktWert {
  name: string;
  identitaet: string;
  zustand: Exclude<Kontaktzustand, "schluessel_geaendert">;
  weg: Weg;
  angelegt: number;
  /** Mailbox id of the contact group. */
  postfach: string;
}

export interface GruppenWert {
  postfach: string;
  angelegt: number;
}

/** Locally stored sync state (Tresor record `abgleich`). */
export interface Stand {
  v: 1;
  /** The „Konto-Gruppe“: id and mailbox id; `postfach` once this device is a member. */
  kontoGruppe?: { gruppe: string; postfachId: string; postfach?: Gruppenpostfach };
  eintraege: Record<string, Eintrag>;
  /** Welcomes from own devices whose item has not arrived yet (mailbox id, Welcome, ms). */
  wartend: { postfach: string; welcome: string; zeit: number }[];
}

/** Linking snapshot inside the sealed package (kern `Kopplungspaket.daten`). */
export interface Kopplungsdaten {
  v: 1;
  /** One-time server ticket that lets the new device join the account. */
  ticket: string;
  kontoGruppe: { gruppe: string; postfachId: string };
  eintraege: Eintrag[];
}

export const STAND = "abgleich";
export const MAX_WARTEND = 500;
/** Unmatched own-device Welcomes are dropped after 4 days (the server keeps no item longer). */
export const WARTEND_MS = 4 * 24 * 3600 * 1000;
const MAX_SCHLUESSEL = 120;
const MAX_GERAETENAME = 40;

export function leererStand(): Stand {
  return { v: 1, eintraege: {}, wartend: [] };
}

/** True if `neu` beats `alt` (last writer wins). */
export function neuer(neu: Eintrag, alt: Eintrag | undefined): boolean {
  if (!alt) return true;
  return neu.z > alt.z || (neu.z === alt.z && neu.g > alt.g);
}

/** Merges received items; returns the ones that won (to be applied). */
export function zusammenfuehren(s: Stand, liste: unknown[]): Eintrag[] {
  const gewonnen: Eintrag[] = [];
  for (const x of liste) {
    const e = eintragLesen(x);
    if (!e || !neuer(e, s.eintraege[e.s])) continue;
    s.eintraege[e.s] = e;
    gewonnen.push(e);
  }
  return gewonnen;
}

/** Sets an own value; returns the new item, or undefined if the value is unchanged. */
export function setzen(s: Stand, schluessel: string, wert: unknown, geraet: string, jetzt: number): Eintrag | undefined {
  const alt = s.eintraege[schluessel];
  if (alt && gleichJson(alt.w, wert)) return undefined;
  const e: Eintrag = { s: schluessel, z: Math.max(jetzt, alt ? alt.z + 1 : 0), g: geraet, w: wert };
  s.eintraege[schluessel] = e;
  return e;
}

function gleichJson(a: unknown, b: unknown): boolean {
  return JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
}

function eintragLesen(x: unknown): Eintrag | undefined {
  if (!x || typeof x !== "object") return undefined;
  const o = x as Record<string, unknown>;
  if (typeof o.s !== "string" || o.s.length > MAX_SCHLUESSEL) return undefined;
  if (typeof o.z !== "number" || !Number.isFinite(o.z) || typeof o.g !== "string" || o.g.length > 32) return undefined;
  const w = o.w ?? null;
  const art = o.s.split(":")[0];
  const gueltig =
    w === null ||
    (art === "kontakt" && kontaktWertLesen(w) !== undefined) ||
    (art === "gruppe" && gruppenWertLesen(w) !== undefined) ||
    (o.s === "einstellungen" && einstellungenLesen(w) !== undefined) ||
    (art === "quittungen" && quittungsWertLesen(w) !== undefined) ||
    (art === "geraet" && geraetenameLesen(w) !== undefined);
  if (!gueltig) return undefined;
  return { s: o.s, z: o.z, g: o.g, w };
}

const WEGE: readonly string[] = ["qr", "code", "name"];

export function kontaktWertLesen(w: unknown): KontaktWert | undefined {
  if (!w || typeof w !== "object") return undefined;
  const o = w as Record<string, unknown>;
  if (
    typeof o.name !== "string" ||
    o.name.length > 64 ||
    typeof o.identitaet !== "string" ||
    o.identitaet.length > 4096 ||
    (o.zustand !== "verifiziert" && o.zustand !== "unverifiziert") ||
    typeof o.weg !== "string" ||
    !WEGE.includes(o.weg) ||
    typeof o.angelegt !== "number" ||
    typeof o.postfach !== "string" ||
    o.postfach.length !== 43
  ) {
    return undefined;
  }
  return {
    name: o.name,
    identitaet: o.identitaet,
    zustand: o.zustand,
    weg: o.weg as Weg,
    angelegt: o.angelegt,
    postfach: o.postfach,
  };
}

export function gruppenWertLesen(w: unknown): GruppenWert | undefined {
  if (!w || typeof w !== "object") return undefined;
  const o = w as Record<string, unknown>;
  if (typeof o.postfach !== "string" || o.postfach.length !== 43 || typeof o.angelegt !== "number") return undefined;
  return { postfach: o.postfach, angelegt: o.angelegt };
}

export function einstellungenLesen(w: unknown): { selbstloeschen: Regel } | undefined {
  if (!w || typeof w !== "object") return undefined;
  const r = (w as Record<string, unknown>).selbstloeschen as Record<string, unknown> | undefined;
  if (!r || typeof r !== "object") return undefined;
  const regel = { nachAnsehen: Number(r.nachAnsehen), ungesehen: Number(r.ungesehen) };
  return regelGueltig(regel) ? { selbstloeschen: regel } : undefined;
}

export function geraetenameLesen(w: unknown): string | undefined {
  if (!w || typeof w !== "object") return undefined;
  const n = (w as Record<string, unknown>).name;
  if (typeof n !== "string") return undefined;
  const t = n.trim();
  return t && t.length <= MAX_GERAETENAME ? t : undefined;
}

/** Synced part of a contact (a local key change keeps the verification state from before). */
export function kontaktWert(k: Kontakt): KontaktWert {
  return {
    name: k.name,
    identitaet: k.identitaet,
    zustand: k.zustand === "schluessel_geaendert" ? (k.vorher ?? "unverifiziert") : k.zustand,
    weg: k.weg,
    angelegt: k.angelegt,
    postfach: k.postfach.id,
  };
}

/**
 * Applies the synced verification state, way and creation time to the local contact (a peer
 * may have reached this device directly, with its own way and time). Only for the same account
 * identity: a verification of other keys never carries over (PC-12).
 */
export function zustandUebernehmen(k: Kontakt, w: KontaktWert): Kontakt {
  if (w.identitaet !== k.identitaet) return k;
  const zustand = k.zustand === "schluessel_geaendert" ? { vorher: w.zustand } : { zustand: w.zustand };
  const neu: Kontakt = { ...k, ...zustand, weg: w.weg, angelegt: w.angelegt };
  return kontaktWert(neu).zustand === kontaktWert(k).zustand && neu.weg === k.weg && neu.angelegt === k.angelegt ? k : neu;
}

/** Name for a device without a synced name. */
export function standardGeraetename(ua: string): string {
  const geraet = /iPhone|iPad/.test(ua)
    ? /iPad/.test(ua)
      ? "iPad"
      : "iPhone"
    : /Android/.test(ua)
      ? "Android"
      : /Mac OS X|Macintosh/.test(ua)
        ? "Mac"
        : /Windows/.test(ua)
          ? "Windows"
          : /Linux/.test(ua)
            ? "Linux"
            : "Gerät";
  const browser = /Edg\//.test(ua)
    ? "Edge"
    : /Firefox\//.test(ua)
      ? "Firefox"
      : /Chrome\//.test(ua)
        ? "Chrome"
        : /Safari\//.test(ua)
          ? "Safari"
          : "";
  return browser ? `${browser} auf ${geraet}` : geraet;
}

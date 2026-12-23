// Read receipts and typing switch „Lesebestätigungen“ (R-35, D-40, AE-23) – the rules, as in
// `crates/klient/src/quittungen.rs` and `nachrichten/steuerung.rs` (wire format:
// docs/protokoll.md „Chat signals v2“). One switch global (default on) plus an optional
// per-chat override; it covers the typing indicator too.
//
// Coupling: a side that is off sends neither `gelesen` nor `tippt`, ignores incoming ones and
// drops the stored read state. A member whose setting has not arrived yet counts as off.
import { b64, zufall } from "./bytes";
import { MAX_GELESEN_BIS, type Chat, type Inhalt, type Teilnahme } from "./inhalt";

/** Why an „off“ in a group only hides (AU-41); shown in the group info and the settings. */
export const GRUPPENHINWEIS =
  "In Gruppen gehen Lesebestätigungen und „tippt“ verschlüsselt an alle Mitglieder gemeinsam – das ist viel " +
  "schneller als einzeln an jedes. Wer sie ausschaltet, sendet keine und sieht die der anderen nicht; die anderen " +
  "sehen sich weiter gegenseitig.";

/** Acknowledged ids kept per member before unknown ones are dropped. */
export const MAX_GELESEN_DURCH = 4096;

/** Sync item key: global switch, or the override of one chat. */
export const quittungsSchluessel = (chat?: string): string => (chat ? `quittungen:${chat}` : "quittungen");

/** Value of a sync item; undefined if malformed (`null` is valid and handled by the caller). */
export function quittungsWertLesen(w: unknown): { an: boolean } | undefined {
  const an = w && typeof w === "object" ? (w as Record<string, unknown>).an : undefined;
  return typeof an === "boolean" ? { an } : undefined;
}

/** The switches of this account (stored in `Kontodaten`). */
export interface Quittungswahl {
  global: boolean;
  chats: Record<string, boolean>;
}

/** Own effective switch in a chat. */
export function eigenAn(w: Quittungswahl, chat: string): boolean {
  return Object.hasOwn(w.chats, chat) ? w.chats[chat]! : w.global;
}

type Gelesen = Extract<Inhalt, { art: "gelesen" }>;

function gelesen(an: boolean, zeit: number, bis?: string[]): Gelesen {
  const i: Gelesen = { v: 2, art: "gelesen", id: b64(zufall(16)), zeit, an };
  if (bis?.length) i.bis = bis;
  return i;
}

const einreihen = (c: Chat, i: Inhalt) => (c.steuerAusgang = [...(c.steuerAusgang ?? []), i]);

/**
 * Whether this side may send read positions or `tippt`. 1:1: own switch on and the contact's
 * setting known and on. Groups (AU-39): own switch on and at least one other member not off.
 */
export function sendenErlaubt(c: Chat, t: Teilnahme, an: boolean): boolean {
  if (!an || t.konto) return false;
  const aus = c.quittungenAusVon ?? [];
  if (t.gruppe) return t.gruppe.mitglieder.some((m) => !m.eigen && !aus.includes(m.identitaet));
  if (aus.length) return false;
  // Stored before this feature: allowed until the contact reports off.
  return !c.quittungenBekannt || (!!t.kontakt && c.quittungenBekannt.includes(t.kontakt.identitaet));
}

/** Queues the setting without positions (new chat, switched on or off). */
export function ansagen(c: Chat, an: boolean, jetzt: number): void {
  einreihen(c, gelesen(an, jetzt));
}

/** Queues `gelesen` for viewed messages not reported yet, if allowed; true if one was queued. */
export function gelesenEinreihen(c: Chat, t: Teilnahme, an: boolean, jetzt: number): boolean {
  if (!sendenErlaubt(c, t, an)) return false;
  const offen = c.nachrichten.filter((n) => !n.eigen && !n.gemeldet && n.angesehen !== undefined);
  for (let i = 0; i < offen.length; i += MAX_GELESEN_BIS) {
    einreihen(c, gelesen(true, jetzt, offen.slice(i, i + MAX_GELESEN_BIS).map((n) => n.id)));
  }
  for (const n of offen) n.gemeldet = true;
  return offen.length > 0;
}

/** Every viewed message is acknowledged again (one side was off meanwhile). */
export function neuMelden(c: Chat): void {
  for (const n of c.nachrichten) delete n.gemeldet;
}

/** A queued `gelesen` with read positions. */
export const traegtPosition = (i: Inhalt): boolean => i.art === "gelesen" && i.bis !== undefined;

/** The effective own switch of a chat changed; `melden`: this device tells the other members. */
export function umschalten(c: Chat, t: Teilnahme, an: boolean, melden: boolean, jetzt: number): void {
  neuMelden(c);
  if (an) {
    if (!melden) return;
    ansagen(c, true, jetzt);
    gelesenEinreihen(c, t, true, jetzt);
    return;
  }
  delete c.gelesenDurch;
  c.steuerAusgang = (c.steuerAusgang ?? []).filter((i) => i.art !== "gelesen");
  if (melden) ansagen(c, false, jetzt);
}

/** Applies a received `gelesen` of member `wer`; true if the chat changed. */
export function gelesenAnwenden(c: Chat, t: Teilnahme, wer: string, i: Gelesen, an: boolean, jetzt: number): boolean {
  // Any `gelesen` tells the member's setting; an old chat starts with those it can prove.
  c.quittungenBekannt ??= [...new Set([...Object.keys(c.gelesenDurch ?? {}), ...(c.quittungenAusVon ?? [])])];
  const erstmals = !c.quittungenBekannt.includes(wer);
  if (erstmals) c.quittungenBekannt.push(wer);
  const warAus = c.quittungenAusVon?.includes(wer) === true;
  if (!i.an) {
    if (c.gelesenDurch) delete c.gelesenDurch[wer];
    if (!warAus) c.quittungenAusVon = [...(c.quittungenAusVon ?? []), wer];
    // Positions queued before the opt-out must not leave any more.
    if (!sendenErlaubt(c, t, an)) c.steuerAusgang = c.steuerAusgang?.filter((x) => !traegtPosition(x));
    return true;
  }
  if (warAus) {
    c.quittungenAusVon = c.quittungenAusVon!.filter((x) => x !== wer);
    // The member dropped every position while off.
    neuMelden(c);
  }
  if (warAus || erstmals) gelesenEinreihen(c, t, an, jetzt);
  if (!an) return warAus || erstmals;
  // Kept even for ids not known here yet (sent from a paired device), bounded per member.
  let ids = [...new Set([...(c.gelesenDurch?.[wer] ?? []), ...(i.bis ?? [])])];
  if (ids.length > MAX_GELESEN_DURCH) {
    const eigene = new Set(c.nachrichten.filter((n) => n.eigen).map((n) => n.id));
    ids = ids.filter((x) => eigene.has(x));
  }
  c.gelesenDurch = { ...c.gelesenDurch, [wer]: ids };
  return true;
}

/**
 * Ids of own messages read by every required reader: the contact, or in groups every other
 * member known to have receipts on (at least one). Empty while this side is off.
 */
export function geleseneIds(c: Chat, t: Teilnahme, an: boolean): Set<string> {
  const durch = c.gelesenDurch;
  if (!an || !durch) return new Set();
  const leser = t.kontakt
    ? [t.kontakt.identitaet]
    : (t.gruppe?.mitglieder ?? [])
        .filter(
          (m) =>
            !m.eigen &&
            !c.quittungenAusVon?.includes(m.identitaet) &&
            (c.quittungenBekannt?.includes(m.identitaet) ?? m.identitaet in durch),
        )
        .map((m) => m.identitaet);
  if (!leser.length) return new Set();
  const [erste, ...rest] = leser.map((w) => new Set(durch[w] ?? []));
  return new Set([...erste!].filter((id) => rest.every((s) => s.has(id))));
}

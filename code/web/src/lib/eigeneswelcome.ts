// Own-device Welcomes (frame `eigen`, BA-09) – checks split out of kontogruppe.ts (T-18).
// A Welcome joins only a chat announced by a sync item (or the Konto-Gruppe named in the
// linking package), only with the announced group id, and only when its GroupInfo was signed
// by a leaf of this account (BA-13 PA2-01: the server knows group ids and could otherwise
// hand a newly linked device a forked group under the same id).
import { ApiFehler } from "./api";
import { b64 } from "./bytes";
import { gleich } from "./beziehung";
import type { Gruppen } from "./gruppenliste";
import type { KernZugriff } from "./konto";
import type { Kontakte } from "./kontakte";
import type { Eintrag, Stand } from "./abgleich";
import type { NachrichtenUmgebung } from "./empfangen";
import type { Mitglied } from "../kern/typen";

export type Ziel = { art: "konto" | "kontakt" | "gruppe"; gruppe: string; eintrag?: Eintrag };

/** What an own-device Welcome for this mailbox id is for. */
export async function zielVon(
  s: Stand,
  postfach: string,
  u: { kontakte: Kontakte; gruppen: Gruppen },
): Promise<"unbekannt" | "vorhanden" | Ziel> {
  const kg = s.kontoGruppe;
  if (kg?.postfachId === postfach) return kg.postfach ? "vorhanden" : { art: "konto", gruppe: kg.gruppe };
  for (const e of Object.values(s.eintraege)) {
    if (e.w === null) continue;
    const art = e.s.startsWith("kontakt:") ? "kontakt" : e.s.startsWith("gruppe:") ? "gruppe" : undefined;
    if (!art || (e.w as { postfach?: unknown }).postfach !== postfach) continue;
    const gruppe = e.s.slice(art.length + 1);
    const da = art === "kontakt" ? await u.kontakte.zuGruppe(gruppe) : await u.gruppen.zuGruppe(gruppe);
    return da ? "vorhanden" : { art, gruppe, eintrag: e };
  }
  return "unbekannt";
}

/**
 * Joins the Welcome; returns the group and its members when it is the announced group and was
 * signed by an own device. `ok: false` → the caller discards the joined state.
 */
export async function eigenesWelcomeBeitreten(
  k: KernZugriff,
  z: Ziel,
  welcome: Uint8Array,
): Promise<{ ok: boolean; g: Uint8Array; selbst: Uint8Array; mitglieder: Mitglied[] }> {
  const { gruppe: g, absender } = await k.rufen("beitretenMitAbsender", welcome);
  const selbst = await k.rufen("identitaet");
  const mitglieder = await k.rufen("mitglieder", g);
  const signierer = mitglieder.find((m) => m.index === absender);
  const ok = b64(g) === z.gruppe && !!signierer && gleich(signierer.identitaet, selbst);
  return { ok, g, selbst, mitglieder };
}

/** Key packages of the given own devices from the directory (each call consumes one). */
export async function eigenePakete(
  u: Pick<NachrichtenUmgebung, "k" | "api" | "eigenerName">,
  ids: string[],
  selbst: Uint8Array,
): Promise<{ paket: Uint8Array; ausweis: Uint8Array; postfach: Uint8Array }[]> {
  const name = u.eigenerName?.();
  if (!name || !u.api) return [];
  let geraete;
  try {
    geraete = await u.api.geraeteAbrufen(name);
  } catch (e) {
    if (e instanceof ApiFehler && e.code === "nicht_gefunden") return [];
    throw e;
  }
  const aus = [];
  for (const x of geraete) {
    const info = await u.k.rufen("paketInfo", x.schluesselpaket);
    if (info.benutzername !== name || !gleich(info.identitaet, selbst)) continue;
    if (ids.includes(b64(info.geraetId))) aus.push({ paket: x.schluesselpaket, ausweis: x.ausweis, postfach: x.postfach });
  }
  return aus;
}

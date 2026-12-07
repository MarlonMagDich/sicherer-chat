// Report and block (BA-14 T06; required by the app stores for user-generated content).
// Blocking is local: the account lands on a list in the encrypted store, the 1:1 chat is
// deleted, and later contact requests from that account are discarded unseen.
// A report is sealed on the device to the operator's report key (kern envelope `Meldung`,
// HPKE X-Wing); the server stores only the ciphertext. Nobody else learns of it.
import type { JsonAblage } from "./kontakte";
import type { Nachricht } from "./inhalt";

export interface Blockiert {
  name: string;
  /** Account identity, base64url. */
  identitaet: string;
  /** ms since the epoch. */
  seit: number;
}

const DATENSATZ = "blockiert";

export async function blockierteLesen(a: JsonAblage): Promise<Blockiert[]> {
  return (await a.lesenJson<Blockiert[]>(DATENSATZ)) ?? [];
}

export async function blockierungSetzen(a: JsonAblage, b: Omit<Blockiert, "seit">): Promise<void> {
  const liste = (await blockierteLesen(a)).filter((x) => x.identitaet !== b.identitaet);
  await a.schreibenJson(DATENSATZ, [...liste, { ...b, seit: Date.now() }]);
}

export async function blockierungAufheben(a: JsonAblage, identitaet: string): Promise<void> {
  await a.schreibenJson(
    DATENSATZ,
    (await blockierteLesen(a)).filter((x) => x.identitaet !== identitaet),
  );
}

export const GRUENDE = [
  { wert: "spam", text: "Spam oder Werbung" },
  { wert: "belaestigung", text: "Belästigung oder Beleidigung" },
  { wert: "bedrohung", text: "Bedrohung oder Gewalt" },
  { wert: "illegal", text: "Illegale Inhalte" },
  { wert: "sonstiges", text: "Etwas anderes" },
] as const;

export type Grund = (typeof GRUENDE)[number]["wert"];

/** At most this many messages per report; text is cut per message. */
export const MAX_NACHRICHTEN = 20;
export const MAX_TEXT = 2000;
export const MAX_KOMMENTAR = 1000;

export interface Meldung {
  v: 1;
  /** Reporting account (so the operator can follow up). */
  melder: string;
  /** Reported account(s): name + identity of the chosen messages' senders. */
  gemeldet: { name: string; identitaet: string }[];
  chat: "kontakt" | "gruppe";
  grund: Grund;
  kommentar: string;
  nachrichten: { von: string; zeit: number; text: string; datei?: string }[];
  /** Device time of the report, ms. */
  zeit: number;
}

/** Builds the report from chosen received messages (own messages are never included). */
export function meldungBauen(e: {
  melder: string;
  chat: "kontakt" | "gruppe";
  /** 1:1 chats: the contact (messages carry no sender there). */
  kontakt?: { name: string; identitaet: string };
  grund: Grund;
  kommentar: string;
  nachrichten: Nachricht[];
}): Meldung {
  const fremd = e.nachrichten.filter((n) => !n.eigen).slice(-MAX_NACHRICHTEN);
  if (!fremd.length) throw new Error("Wähle mindestens eine Nachricht aus.");
  const gemeldet = new Map<string, string>();
  const nachrichten = fremd.map((n) => {
    const von = e.kontakt?.name ?? n.absender ?? "?";
    const identitaet = e.kontakt?.identitaet ?? n.absenderIdentitaet ?? "";
    gemeldet.set(identitaet, von);
    return {
      von,
      zeit: n.zeit,
      text: n.text.slice(0, MAX_TEXT),
      ...(n.datei ? { datei: `${n.datei.name} (${n.datei.typ}, Inhalt nicht mitgeschickt)` } : {}),
    };
  });
  return {
    v: 1,
    melder: e.melder,
    gemeldet: [...gemeldet].map(([identitaet, name]) => ({ name, identitaet })),
    chat: e.chat,
    grund: e.grund,
    kommentar: e.kommentar.trim().slice(0, MAX_KOMMENTAR),
    nachrichten,
    zeit: Date.now(),
  };
}

// Local store of real groups (R-06): one encrypted Tresor record `gruppen`. Name, admins and
// members mirror the MLS group (refreshed after every commit); the kern state is the truth.
import { b64 } from "./bytes";
import type { Mitglied } from "../kern/typen";
import type { KernZugriff } from "./konto";
import type { Gruppenpostfach, JsonAblage, Kontakt, KontaktGeraet, Kontakte, Kontaktzustand } from "./kontakte";

/** Maximum accounts per group (R-06, enforced in the kern too). */
export const MAX_MITGLIEDER = 50;
/** Maximum group name length (characters; the kern allows 256 bytes). */
export const MAX_GRUPPENNAME = 60;

/**
 * Received group name for display (PC2-03): no control or invisible format characters (bidi
 * overrides etc.; the zero-width joiner of emoji sequences stays), whitespace collapsed, at most
 * MAX_GRUPPENNAME characters. Empty → undefined.
 */
export function gruppennameSauber(name: string | undefined): string | undefined {
  const n = (name ?? "")
    .replace(/[\p{Cc}\p{Cf}]/gu, (z) => (z === "‍" ? z : z === "\t" || z === "\n" ? " " : ""))
    .replace(/\s+/gu, " ")
    .trim();
  return [...n].slice(0, MAX_GRUPPENNAME).join("") || undefined;
}

/** One account in a group. */
export interface Gruppenmitglied {
  name: string;
  /** Account identity (base64url). */
  identitaet: string;
  admin: boolean;
  /** This account. */
  eigen: boolean;
  /** Leaf indices of its devices (current epoch). */
  leaves: number[];
  geraete: KontaktGeraet[];
}

export interface Gruppeneintrag {
  /** MLS group id, base64url. */
  gruppe: string;
  name: string;
  postfach: Gruppenpostfach;
  mitglieder: Gruppenmitglied[];
  /** This account is admin. */
  admin: boolean;
  angelegt: number;
  /** Own leave requested (ms) and the epoch of the proposals. */
  verlassen?: { zeit: number; epoche: number };
}

/** Marker of a member whose username equals a contact's name but whose account differs. */
export const ANDERES_KONTO = "Anderes Konto als dein Kontakt";

/**
 * How a member is shown: the contact with the same account identity (never matched by name: the
 * username in a credential is chosen by its account, PC-01) or, for everyone else,
 * „Gruppenmitglied“ – unverified, no safety number compared. `warnung` flags a member named like
 * a contact.
 */
export function mitgliedArt(
  m: Pick<Gruppenmitglied, "name" | "identitaet" | "eigen">,
  kontakte: Kontakt[],
): { kontakt?: Kontakt; marke: string; zustand: Kontaktzustand; warnung?: string } {
  if (m.eigen) return { marke: "Du", zustand: "verifiziert" };
  const k = kontakte.find((x) => x.identitaet === m.identitaet);
  if (k) return { kontakt: k, marke: k.zustand === "verifiziert" ? "Kontakt · verifiziert" : "Kontakt", zustand: k.zustand };
  const warnung = kontakte.some((x) => x.name === m.name) ? ANDERES_KONTO : undefined;
  return { marke: "Gruppenmitglied", zustand: "unverifiziert", ...(warnung ? { warnung } : {}) };
}

/**
 * Sender line of a group message, resolved by account identity: a contact → the contact's name,
 * no marker; anyone else → the credential username with „Gruppenmitglied“ (+ `warnung` if a
 * contact has that name). Messages stored without identity (before BA-13) count as unknown.
 */
export function absenderAnzeige(
  n: { absender?: string; absenderIdentitaet?: string },
  kontakte: Kontakt[],
): { name: string; marke: string; warnung?: string } {
  const name = n.absender ?? "";
  if (!n.absenderIdentitaet) return { name, marke: "Gruppenmitglied" };
  const art = mitgliedArt({ name, identitaet: n.absenderIdentitaet, eigen: false }, kontakte);
  if (art.kontakt) return { name: art.kontakt.name, marke: "" };
  return { name, marke: art.marke, ...(art.warnung ? { warnung: art.warnung } : {}) };
}

/** Groups kern members by account. */
export function mitgliederGruppieren(m: Mitglied[], selbst: Uint8Array): Gruppenmitglied[] {
  const nachKonto = new Map<string, Gruppenmitglied>();
  const s = b64(selbst);
  for (const x of m) {
    const id = b64(x.identitaet);
    let g = nachKonto.get(id);
    if (!g) {
      g = { name: x.benutzername, identitaet: id, admin: x.admin, eigen: id === s, leaves: [], geraete: [] };
      nachKonto.set(id, g);
    }
    g.leaves.push(x.index);
    g.geraete.push({ id: b64(x.geraetId), schluessel: b64(x.geraetSchluessel) });
  }
  return [...nachKonto.values()].sort(
    (a, b) => Number(b.eigen) - Number(a.eigen) || a.name.localeCompare(b.name, "de"),
  );
}

/**
 * Joins a group from a Welcome (envelope frame `gruppe`, secret = mailbox id). Accepted only
 * for a real group of ≤ 50 accounts whose Welcome was created (Add committed) by an admin who is
 * a known contact – by account identity – or this account; anything else is dropped (no group
 * spam from strangers, PA-04: the admin list itself is chosen by the group's creator).
 */
export async function welcomeAnnehmen(
  u: { k: KernZugriff; kontakte: Kontakte; gruppen: Gruppen; speichern: () => Promise<void> },
  welcome: Uint8Array,
  postfachId: Uint8Array,
  jetzt = Date.now(),
): Promise<Gruppeneintrag | undefined> {
  if (postfachId.length !== 32) return undefined;
  const { gruppe: g, absender } = await u.k.rufen("beitretenMitAbsender", welcome);
  const id = b64(g);
  const verwerfen = async () => {
    await u.k.rufen("gruppeLoeschen", g).catch(() => undefined);
    await u.speichern();
    return undefined;
  };
  if (await u.gruppen.zuGruppe(id)) return undefined;
  if (await u.kontakte.zuGruppe(id)) return verwerfen();
  const name = gruppennameSauber(await u.k.rufen("gruppenname", g));
  if (!name) return verwerfen();
  const mitglieder = mitgliederGruppieren(await u.k.rufen("mitglieder", g), await u.k.rufen("identitaet"));
  if (mitglieder.length > MAX_MITGLIEDER) return verwerfen();
  const kontakte = await u.kontakte.alle();
  const einlader = mitglieder.find((m) => m.leaves.includes(absender));
  const vertraut =
    !!einlader?.admin && (einlader.eigen || kontakte.some((k) => k.identitaet === einlader.identitaet));
  if (!vertraut) return verwerfen();
  const p = await u.k.rufen("postfach", g);
  const e = await u.gruppen.speichern({
    gruppe: id,
    name,
    postfach: { id: b64(postfachId), token: b64(p.token), epoche: p.epoche },
    mitglieder,
    admin: mitglieder.some((m) => m.eigen && m.admin),
    angelegt: jetzt,
  });
  await u.speichern();
  return e;
}

interface Datensatz {
  v: 1;
  gruppen: Gruppeneintrag[];
}

const DATENSATZ = "gruppen";

export class Gruppen {
  private liste: Gruppeneintrag[] | undefined;
  /** Called after every stored change (own-device sync, BA-09). */
  beiAenderung: (() => void) | undefined;

  constructor(private readonly ablage: JsonAblage) {}

  private async laden(): Promise<Gruppeneintrag[]> {
    this.liste ??= (await this.ablage.lesenJson<Datensatz>(DATENSATZ))?.gruppen ?? [];
    return this.liste;
  }

  private async sichern(): Promise<void> {
    await this.ablage.schreibenJson(DATENSATZ, { v: 1, gruppen: this.liste ?? [] } satisfies Datensatz);
    this.beiAenderung?.();
  }

  /** Forgets the decrypted list (lock). */
  vergessen(): void {
    this.liste = undefined;
  }

  async alle(): Promise<Gruppeneintrag[]> {
    return [...(await this.laden())].sort((a, b) => a.name.localeCompare(b.name, "de"));
  }

  async zuGruppe(gruppe: string): Promise<Gruppeneintrag | undefined> {
    return (await this.laden()).find((g) => g.gruppe === gruppe);
  }

  async speichern(g: Gruppeneintrag): Promise<Gruppeneintrag> {
    const liste = await this.laden();
    const i = liste.findIndex((x) => x.gruppe === g.gruppe);
    if (i >= 0) liste[i] = g;
    else liste.push(g);
    await this.sichern();
    return g;
  }

  async aendern(gruppe: string, f: (g: Gruppeneintrag) => Gruppeneintrag): Promise<Gruppeneintrag> {
    const g = await this.zuGruppe(gruppe);
    if (!g) throw new Error("Gruppe nicht gefunden");
    return this.speichern(f(g));
  }

  async entfernen(gruppe: string): Promise<void> {
    this.liste = (await this.laden()).filter((g) => g.gruppe !== gruppe);
    await this.sichern();
  }
}

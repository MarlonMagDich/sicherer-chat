// Key change detection (R-04). Every leaf of a contact group that is not one of this account's
// devices must carry the contact's stored account identity (Ed25519 + ML-DSA-65); a known device
// must keep its leaf key. Anything else – another identity, a device not co-signed by the known
// identity, a changed credential on a known device – sets the contact to „schluessel_geaendert“:
// the chat is paused until the user acknowledges („Bestätigen“).
//
// Call after joining and after every processed commit (BA-07), and when a contact is shown.
import { b64, ausB64 } from "./bytes";
import { geraetVon, gleich } from "./beziehung";
import type { KernZugriff } from "./konto";
import { schluesselGeaendert, type Kontakt, type Kontakte } from "./kontakte";

/** Checks the group's leaves against the stored contact; stores and returns the result. */
export async function schluesselPruefen(k: KernZugriff, kontakte: Kontakte, kontakt: Kontakt): Promise<Kontakt> {
  const selbst = await k.rufen("identitaet");
  const mitglieder = await k.rufen("mitglieder", ausB64(kontakt.gruppe));
  const bekannt = new Map(kontakt.geraete.map((g) => [g.id, g.schluessel]));
  let neu = kontakt;
  let geaendert = false;
  for (const m of mitglieder) {
    if (gleich(m.identitaet, selbst)) continue;
    const identitaet = b64(m.identitaet);
    const g = geraetVon(m);
    const alt = bekannt.get(g.id);
    if (identitaet !== kontakt.identitaet || (alt !== undefined && alt !== g.schluessel)) {
      neu = schluesselGeaendert(neu, identitaet);
      geaendert = true;
    } else if (alt === undefined && neu.zustand !== "schluessel_geaendert") {
      // A further device co-signed by the known identity (multi-device, BA-09): not a change.
      neu = { ...neu, geraete: [...neu.geraete, g] };
      bekannt.set(g.id, g.schluessel);
      geaendert = true;
    }
  }
  if (!geaendert) return kontakt;
  return kontakte.speichern(neu);
}

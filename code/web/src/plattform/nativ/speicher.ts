// Native `Speicher`: WebView IndexedDB like the web build, but the `ablage` area (the data key,
// already wrapped under the passphrase KEK) is sealed once more with a non-exportable Android
// Keystore key. A copy of the IndexedDB files alone is then useless off the device, even with
// the passphrase.
import type { Bereich, Speicher } from "../typen";
import { ausB64, type SchluesselablagePlugin, zuB64 } from "./bruecke";

export class VersiegelterSpeicher implements Speicher {
  constructor(
    private innen: Speicher,
    private plugin: SchluesselablagePlugin,
  ) {}

  async lesen(bereich: Bereich, schluessel: string): Promise<Uint8Array | undefined> {
    const roh = await this.innen.lesen(bereich, schluessel);
    if (!roh || bereich !== "ablage") return roh;
    const { daten } = await this.plugin.oeffnen({ daten: zuB64(roh) });
    return ausB64(daten);
  }

  async schreiben(bereich: Bereich, schluessel: string, wert: Uint8Array): Promise<void> {
    if (bereich === "ablage") wert = ausB64((await this.plugin.versiegeln({ daten: zuB64(wert) })).daten);
    await this.innen.schreiben(bereich, schluessel, wert);
  }

  entfernen(bereich: Bereich, schluessel: string): Promise<void> {
    return this.innen.entfernen(bereich, schluessel);
  }

  schluessel(bereich: Bereich): Promise<string[]> {
    return this.innen.schluessel(bereich);
  }

  async leeren(): Promise<void> {
    await this.innen.leeren();
    await this.plugin.vergessen();
  }
}

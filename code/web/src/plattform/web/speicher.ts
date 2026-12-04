// Web `Speicher`: one IndexedDB database with an object store per area.
import type { Bereich, Speicher } from "../typen";

const NAME = "sicherer-chat";
const VERSION = 1;
const BEREICHE: Bereich[] = ["daten", "ablage"];

function anfrage<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((ok, nein) => {
    r.onsuccess = () => ok(r.result);
    r.onerror = () => nein(r.error ?? new Error("IndexedDB-Fehler"));
  });
}

export class IdbSpeicher implements Speicher {
  private db: Promise<IDBDatabase> | undefined;

  constructor(private readonly idb?: IDBFactory) {}

  private oeffnen(): Promise<IDBDatabase> {
    this.db ??= new Promise((ok, nein) => {
      const r = (this.idb ?? indexedDB).open(NAME, VERSION);
      r.onupgradeneeded = () => {
        for (const b of BEREICHE) {
          if (!r.result.objectStoreNames.contains(b)) r.result.createObjectStore(b);
        }
      };
      r.onsuccess = () => ok(r.result);
      r.onerror = () => nein(r.error ?? new Error("IndexedDB nicht verfügbar"));
    });
    return this.db;
  }

  private async speicher(bereich: Bereich, modus: IDBTransactionMode): Promise<IDBObjectStore> {
    return (await this.oeffnen()).transaction(bereich, modus).objectStore(bereich);
  }

  async lesen(bereich: Bereich, schluessel: string): Promise<Uint8Array | undefined> {
    const wert: unknown = await anfrage((await this.speicher(bereich, "readonly")).get(schluessel));
    return wert instanceof Uint8Array ? wert : undefined;
  }

  async schreiben(bereich: Bereich, schluessel: string, wert: Uint8Array): Promise<void> {
    await anfrage((await this.speicher(bereich, "readwrite")).put(wert, schluessel));
  }

  async entfernen(bereich: Bereich, schluessel: string): Promise<void> {
    await anfrage((await this.speicher(bereich, "readwrite")).delete(schluessel));
  }

  async schluessel(bereich: Bereich): Promise<string[]> {
    const k = await anfrage((await this.speicher(bereich, "readonly")).getAllKeys());
    return k.map(String);
  }

  async leeren(): Promise<void> {
    const db = await this.oeffnen();
    const t = db.transaction(BEREICHE, "readwrite");
    for (const b of BEREICHE) t.objectStore(b).clear();
    await new Promise<void>((ok, nein) => {
      t.oncomplete = () => ok();
      t.onerror = () => nein(t.error ?? new Error("IndexedDB-Fehler"));
    });
  }
}

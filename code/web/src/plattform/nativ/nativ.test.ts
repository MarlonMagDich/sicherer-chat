import { IDBFactory } from "fake-indexeddb";
import { describe, expect, it } from "vitest";
import type { SchluesselablagePlugin } from "./bruecke";
import { ausB64, zuB64 } from "./bruecke";
import { nativPlattform } from ".";

/** Fake Keystore: XOR with a device byte, plus a marker; `vergessen` makes old blobs unreadable. */
function fakeSiegel() {
  let geraet = 0x5a;
  let gesiegelt = 0;
  const p: SchluesselablagePlugin = {
    async versiegeln({ daten }) {
      gesiegelt++;
      return { daten: zuB64(Uint8Array.from([0xee, geraet, ...ausB64(daten).map((b) => b ^ geraet)])) };
    },
    async oeffnen({ daten }) {
      const b = ausB64(daten);
      if (b[0] !== 0xee || b[1] !== geraet) throw new Error("Schlüssel fehlt");
      return { daten: zuB64(b.subarray(2).map((x) => x ^ geraet)) };
    },
    async vergessen() {
      geraet++;
    },
  };
  return { p, anzahl: () => gesiegelt };
}

describe("native platform", () => {
  it("seals the wrapped data key with the device key and still unlocks", async () => {
    const idb = new IDBFactory();
    const s = fakeSiegel();
    const p = nativPlattform(idb, s.p);
    expect(p.art).toBe("nativ");
    expect(p.arbeiter.verfuegbar()).toBe(false);
    const kek = () => new Uint8Array(32).fill(7);
    const ab = { salz: new Uint8Array(16).fill(1), speicherKib: 8, durchlaeufe: 1 };
    await p.schluesselablage.einrichten(kek(), ab);
    expect(s.anzahl()).toBe(1);
    // Raw IndexedDB holds only the sealed form.
    const roh = nativPlattform(idb, { ...s.p, oeffnen: async (o) => o });
    const versiegelt = await roh.speicher.lesen("ablage", (await roh.speicher.schluessel("ablage"))[0]);
    expect(versiegelt?.[0]).toBe(0xee);
    expect(await p.schluesselablage.ableitung()).toEqual(ab);
    expect(await p.schluesselablage.entsperren(kek())).toBeDefined();
    expect(await p.schluesselablage.entsperren(new Uint8Array(32))).toBeUndefined();
    // Data area is not sealed (already encrypted with the data key).
    await p.speicher.schreiben("daten", "x", new Uint8Array([1, 2]));
    expect(await p.speicher.lesen("daten", "x")).toEqual(new Uint8Array([1, 2]));
    expect(s.anzahl()).toBe(1);
  });

  it("without the device key the stored key cannot be opened; clearing forgets the device key", async () => {
    const s = fakeSiegel();
    const p = nativPlattform(new IDBFactory(), s.p);
    await p.schluesselablage.einrichten(new Uint8Array(32), { salz: new Uint8Array(16), speicherKib: 8, durchlaeufe: 1 });
    await s.p.vergessen();
    await expect(p.schluesselablage.ableitung()).rejects.toThrow();
    await p.speicher.leeren();
    expect(await p.schluesselablage.vorhanden()).toBe(false);
  });
});

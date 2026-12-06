import { IDBFactory } from "fake-indexeddb";
import { afterEach, describe, expect, it } from "vitest";
import { erkennen, nativRegistrieren, plattform, plattformSetzen, waehlen, webPlattform } from ".";
import type { Plattform } from ".";

const g = globalThis as { Capacitor?: unknown; indexedDB?: unknown };

afterEach(() => {
  delete g.Capacitor;
  plattformSetzen(undefined);
});

describe("platform selection", () => {
  it("web by default, native only with a registered native implementation", () => {
    expect(waehlen({ nativ: false }).art).toBe("web");
    expect(waehlen({ nativ: true }, undefined).art).toBe("web");
    const nativ: Plattform = { ...webPlattform(new IDBFactory()), art: "nativ" };
    expect(waehlen({ nativ: true }, () => nativ)).toBe(nativ);
    expect(waehlen({ nativ: false }, () => nativ).art).toBe("web");
  });

  it("detects the Capacitor shell and uses the registered factory once", () => {
    expect(erkennen()).toEqual({ nativ: false });
    g.Capacitor = { isNativePlatform: () => true };
    expect(erkennen()).toEqual({ nativ: true });
    let erzeugt = 0;
    nativRegistrieren(() => {
      erzeugt++;
      return { ...webPlattform(new IDBFactory()), art: "nativ" };
    });
    expect(plattform().art).toBe("nativ");
    expect(plattform().art).toBe("nativ");
    expect(erzeugt).toBe(1);
  });

  it("web storage keeps areas apart and clears everything", async () => {
    const p = webPlattform(new IDBFactory());
    await p.speicher.schreiben("daten", "x", new Uint8Array([1]));
    await p.speicher.schreiben("ablage", "x", new Uint8Array([2]));
    expect(await p.speicher.lesen("daten", "x")).toEqual(new Uint8Array([1]));
    expect(await p.speicher.lesen("ablage", "x")).toEqual(new Uint8Array([2]));
    await p.speicher.leeren();
    expect(await p.speicher.schluessel("daten")).toEqual([]);
    expect(await p.speicher.schluessel("ablage")).toEqual([]);
    expect(p.push.verfuegbar()).toBe(false);
    expect(p.push.erlaubnis()).toBe("verweigert");
    expect(p.kamera.verfuegbar()).toBe(false);
  });
});

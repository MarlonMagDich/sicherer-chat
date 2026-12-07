import { readFileSync } from "node:fs";
import { IDBFactory } from "fake-indexeddb";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { initSync } from "../kern/pkg/kern.js";
import { befehle } from "../kern/befehle";
import { webPlattform } from "../plattform";
import type { Plattform } from "../plattform";
import { Tresor, type Ableiten } from "./speicher";

// Real Argon2id from the wasm core, with the core's minimum cost to keep tests fast.
const argon2id: Ableiten = async (p, s, m, t) => befehle.argon2id(p, s, m, t);
const KLEIN = { speicherKib: 19 * 1024, durchlaeufe: 2 };
const text = new TextEncoder();

let p: Plattform;
let tresor: Tresor;

beforeAll(() => {
  initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
});

beforeEach(() => {
  p = webPlattform(new IDBFactory());
  tresor = new Tresor(p, argon2id, KLEIN);
});

describe("Tresor", () => {
  it("round trip through a fresh instance", async () => {
    await tresor.einrichten("richtiges Pferd Batterie");
    await tresor.schreiben("kern", text.encode("geheimer Zustand"));
    await tresor.schreibenJson("konto", { name: "alice" });
    tresor.sperren();
    expect(tresor.offen).toBe(false);
    await expect(tresor.lesen("kern")).rejects.toThrow("gesperrt");

    const zweiter = new Tresor(p, argon2id, KLEIN);
    expect(await zweiter.eingerichtet()).toBe(true);
    expect(await zweiter.entsperren("richtiges Pferd Batterie")).toBe(true);
    expect(new TextDecoder().decode(await zweiter.lesen("kern"))).toBe("geheimer Zustand");
    expect(await zweiter.lesenJson("konto")).toEqual({ name: "alice" });
  });

  it("raw records are unreadable and bound to their name", async () => {
    await tresor.einrichten("pass wort eins");
    const klar = text.encode("sichtbar? nein sichtbar");
    let a = "";
    const gespeichert = async () => (a = (await p.speicher.schluessel("daten")).find((n) => n !== "namen")!);
    await tresor.schreiben("a", klar);
    const roh = (await p.speicher.lesen("daten", await gespeichert()))!;
    expect(roh[0]).toBe(1);
    expect(Buffer.from(roh).includes(Buffer.from("sichtbar"))).toBe(false);
    const ablage = new TextDecoder().decode((await p.speicher.lesen("ablage", "datenschluessel"))!);
    expect(ablage).not.toContain("pass wort");
    // Swapping a record under another name fails authentication.
    await tresor.schreiben("b", text.encode("anders"));
    const b = (await p.speicher.schluessel("daten")).find((n) => n !== "namen" && n !== a)!;
    await p.speicher.schreiben("daten", b, roh);
    await expect(tresor.lesen("b")).rejects.toThrow();
  });

  it("PC-13: record names are not stored in plaintext; old stores are migrated on unlock", async () => {
    await tresor.einrichten("pass wort eins");
    await tresor.schreiben("chat:gruppe-1", text.encode("x"));
    const namen = await p.speicher.schluessel("daten");
    expect(namen.join(" ")).not.toContain("gruppe-1");
    // A store from before PC-13: record under its plaintext name.
    const roh = tresor as unknown as { rohSchreiben(n: string, d: Uint8Array): Promise<void> };
    await roh.rohSchreiben("datei:alt", text.encode("alte Datei"));
    expect(await p.speicher.schluessel("daten")).toContain("datei:alt");
    tresor.sperren();
    expect(await tresor.entsperren("pass wort eins")).toBe(true);
    expect(await p.speicher.schluessel("daten")).not.toContain("datei:alt");
    expect(new TextDecoder().decode(await tresor.lesen("datei:alt"))).toBe("alte Datei");
    expect(new TextDecoder().decode(await tresor.lesen("chat:gruppe-1"))).toBe("x");
    await tresor.entfernen("datei:alt");
    expect(await tresor.lesen("datei:alt")).toBeUndefined();
  });

  it("wrong passphrase does not open", async () => {
    await tresor.einrichten("richtig richtig");
    tresor.sperren();
    expect(await tresor.entsperren("falsch falsch")).toBe(false);
    expect(tresor.offen).toBe(false);
  });

  it("passphrase change re-wraps without touching records", async () => {
    await tresor.einrichten("alt alt alt");
    await tresor.schreiben("kern", text.encode("x"));
    const kern = (await p.speicher.schluessel("daten")).find((n) => n !== "namen")!;
    const vorher = await p.speicher.lesen("daten", kern);
    const salzVorher = (await p.schluesselablage.ableitung())!.salz;
    expect(await tresor.passphraseAendern("falsch", "neu neu neu")).toBe(false);
    expect(await tresor.passphraseAendern("alt alt alt", "neu neu neu")).toBe(true);
    expect(await p.speicher.lesen("daten", kern)).toEqual(vorher);
    expect((await p.schluesselablage.ableitung())!.salz).not.toEqual(salzVorher);
    tresor.sperren();
    expect(await tresor.entsperren("alt alt alt")).toBe(false);
    expect(await tresor.entsperren("neu neu neu")).toBe(true);
    expect(new TextDecoder().decode(await tresor.lesen("kern"))).toBe("x");
  });

  it("deletion removes key and records", async () => {
    await tresor.einrichten("weg damit");
    await tresor.schreiben("kern", text.encode("x"));
    await tresor.loeschen();
    expect(await tresor.eingerichtet()).toBe(false);
    expect(await p.speicher.schluessel("daten")).toEqual([]);
  });
});

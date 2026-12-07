import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { befehleErstellen } from "../kern/befehle";
import { initSync, meldestelleNeu, meldungOeffnen } from "../kern/pkg/kern.js";
import { MELDESTELLE_SCHLUESSEL } from "../meldestelle-schluessel";
import type { Nachricht } from "./inhalt";
import { blockierteLesen, blockierungAufheben, blockierungSetzen, MAX_NACHRICHTEN, meldungBauen } from "./melden";

const n = (id: string, eigen: boolean, text: string, extra: Partial<Nachricht> = {}): Nachricht => ({
  id,
  eigen,
  text,
  zeit: 1000,
  empfangen: 1000,
  ...extra,
});

describe("Melden und Blockieren", () => {
  beforeAll(() => {
    initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
  });

  it("baut die Meldung nur aus empfangenen Nachrichten, begrenzt Anzahl und Länge", () => {
    const m = meldungBauen({
      melder: "dora",
      chat: "gruppe",
      grund: "belaestigung",
      kommentar: "  bitte prüfen  ",
      nachrichten: [
        n("1", true, "eigene"),
        n("2", false, "x".repeat(5000), { absender: "eve", absenderIdentitaet: "ID-E" }),
        ...Array.from({ length: 30 }, (_, i) => n(`f${i}`, false, `f${i}`, { absender: "mallory", absenderIdentitaet: "ID-M" })),
      ],
    });
    expect(m.nachrichten).toHaveLength(MAX_NACHRICHTEN);
    expect(m.nachrichten.some((x) => x.text === "eigene")).toBe(false);
    expect(m.gemeldet).toEqual([{ name: "mallory", identitaet: "ID-M" }]);
    expect(m.kommentar).toBe("bitte prüfen");
    const kurz = meldungBauen({ melder: "d", chat: "gruppe", grund: "spam", kommentar: "", nachrichten: [n("2", false, "x".repeat(5000), { absender: "eve" })] });
    expect(kurz.nachrichten[0]!.text).toHaveLength(2000);
    expect(() => meldungBauen({ melder: "d", chat: "kontakt", grund: "spam", kommentar: "", nachrichten: [n("1", true, "a")] })).toThrow();
  });

  it("Dateien werden nur mit Namen gemeldet", () => {
    const datei = { ref: "r", schluessel: "GEHEIM", hash: "h", name: "bild.jpg", typ: "image/jpeg", groesse: 1 };
    const m = meldungBauen({
      melder: "d",
      chat: "kontakt",
      kontakt: { name: "eve", identitaet: "ID-E" },
      grund: "illegal",
      kommentar: "",
      nachrichten: [n("1", false, "", { datei: datei as never })],
    });
    expect(JSON.stringify(m)).not.toContain("GEHEIM");
    expect(m.nachrichten[0]!.datei).toContain("bild.jpg");
  });

  it("Sperrliste: setzen ohne Doppel, aufheben", async () => {
    const daten = new Map<string, unknown>();
    const a = {
      lesenJson: async <T,>(k: string) => daten.get(k) as T | undefined,
      schreibenJson: async (k: string, v: unknown) => void daten.set(k, v),
    };
    await blockierungSetzen(a, { name: "eve", identitaet: "E" });
    await blockierungSetzen(a, { name: "eve", identitaet: "E" });
    expect((await blockierteLesen(a)).map((b) => b.name)).toEqual(["eve"]);
    await blockierungAufheben(a, "E");
    expect(await blockierteLesen(a)).toEqual([]);
  });

  it("die Meldung ist nur mit dem Betreiberschlüssel lesbar", () => {
    const b = befehleErstellen();
    const { geheim, oeffentlich } = meldestelleNeu() as { geheim: Uint8Array; oeffentlich: Uint8Array };
    const text = new TextEncoder().encode('{"v":1}');
    const u = b.meldungVerschliessen(oeffentlich, text);
    expect(new TextDecoder().decode(meldungOeffnen(geheim, u))).toBe('{"v":1}');
    // The compiled-in production key is a valid X-Wing key (1216 bytes).
    expect(atob(MELDESTELLE_SCHLUESSEL)).toHaveLength(1216);
    expect(() => meldungOeffnen(meldestelleNeu().geheim, u)).toThrow();
  });
});

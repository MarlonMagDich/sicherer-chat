import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { initSync } from "./pkg/kern.js";
import { befehle, bearbeiten } from "./befehle";

const text = new TextEncoder();

describe("kern (wasm)", () => {
  beforeAll(() => {
    initSync({ module: readFileSync(new URL("./pkg/kern_bg.wasm", import.meta.url)) });
  });

  it("self-test", () => {
    expect(befehle.selbsttest()).toMatch(/^ok: suite 0x004E, epoch 2, 2 members/);
  });

  it("round trip: group, envelope, messages, state export", () => {
    befehle.neu("bob");
    const bobState = befehle.exportieren();
    const bobId = befehle.identitaet();
    const bobAusweis = befehle.postfachausweis();
    const [paket] = befehle.schluesselpakete(1);
    const bobNachKp = befehle.exportieren();
    expect(bobNachKp.length).toBeGreaterThan(bobState.length);

    befehle.neu("alice");
    const aliceId = befehle.identitaet();
    const gruppe = befehle.gruppeErstellen();
    const aus = befehle.hinzufuegen(gruppe, [paket!]);
    expect(aus.epoche).toBe(0);
    befehle.bestaetigt(gruppe);
    const umschlag = befehle.verschliessen(bobAusweis, bobId, 1, aus.welcome!);
    const nachricht = befehle.senden(gruppe, text.encode("Hallo Bob"));
    const nummerAlice = befehle.sicherheitsnummer(bobId);
    const alice = befehle.exportieren();

    befehle.laden(bobNachKp);
    const offen = befehle.oeffnen(umschlag);
    expect(offen.art).toBe(1);
    expect(befehle.beitreten(offen.nutzlast)).toEqual(gruppe);
    const e = befehle.empfangen(gruppe, nachricht, false);
    expect(e.art).toBe("nachricht");
    if (e.art === "nachricht") expect(new TextDecoder().decode(e.daten)).toBe("Hallo Bob");
    expect(befehle.mitglieder(gruppe).map((m) => m.benutzername).sort()).toEqual(["alice", "bob"]);
    const nummerBob = befehle.sicherheitsnummer(aliceId);
    expect(nummerBob.ziffern).toBe(nummerAlice.ziffern);
    expect(nummerBob.bloecke).toHaveLength(12);
    const pb = befehle.postfach(gruppe);

    befehle.laden(alice);
    expect(befehle.postfach(gruppe).id).toEqual(pb.id);
    expect(bearbeiten({ nr: 7, befehl: "beitreten", args: [new Uint8Array(3)] })).toMatchObject({
      nr: 7,
      fehler: expect.stringMatching(/format/),
    });
    befehle.schliessen();
    expect(bearbeiten({ nr: 8, befehl: "identitaet", args: [] })).toEqual({ nr: 8, fehler: "keine Sitzung" });
  });

  it("argon2id", () => {
    const k = befehle.argon2id(text.encode("geheim"), new Uint8Array(16), 19 * 1024, 2);
    expect(k).toHaveLength(32);
    expect(() => befehle.argon2id(text.encode("x"), new Uint8Array(16), 1024, 2)).toThrow(/minimum/);
  });
});

// Passkey unlock (AE-23): second wrapper of the data key under the PRF secret.
import { IDBFactory } from "fake-indexeddb";
import { afterEach, describe, expect, it, vi } from "vitest";
import { webPlattform, type Plattform } from "../plattform";
import { WebPasskey } from "../plattform/web/passkey";
import { sha256 } from "./bytes";
import { Tresor } from "./speicher";

const ableiten = async (p: Uint8Array, s: Uint8Array) => sha256(new Uint8Array([...p, ...s]));

/** Authenticator with one credential: the secret depends only on the salt. */
function plattform(prf = true): { p: Plattform; abfragen: ReturnType<typeof vi.fn> } {
  const p = webPlattform(new IDBFactory());
  const geheim = (salz: Uint8Array) => sha256(new Uint8Array([7, ...salz]));
  const abfragen = vi.fn(async (d: { salz: Uint8Array }) => geheim(d.salz));
  const daten = { id: new Uint8Array([1, 2, 3]), salz: new Uint8Array(32).fill(5) };
  p.passkey = {
    verfuegbar: () => Promise.resolve(true),
    anlegen: async () => (prf ? { daten, geheimnis: await geheim(daten.salz) } : undefined),
    abfragen,
  };
  return { p, abfragen };
}
const tresor = (p: Plattform) => new Tresor(p, ableiten, { speicherKib: 8, durchlaeufe: 1 });

describe("Entsperren mit Passkey", () => {
  it("öffnet denselben Speicher, auch nach einer neuen Passphrase; die Passphrase gilt weiter", async () => {
    const { p } = plattform();
    const t = tresor(p);
    await t.einrichten("alt");
    await t.schreiben("x", new Uint8Array([42]));
    expect(await t.passkeyEingerichtet()).toBe(false);
    expect(await t.passkeyEinrichten("falsch")).toBe("falsche_passphrase");
    expect(await t.passkeyEingerichtet()).toBe(false);
    expect(await t.passkeyEinrichten("alt")).toBe("ok");
    expect(await t.passphraseAendern("alt", "neu")).toBe(true);
    const u = tresor(p);
    expect(await u.entsperrenMitPasskey()).toBe(true);
    expect(await u.lesen("x")).toEqual(new Uint8Array([42]));
    expect(await tresor(p).entsperren("neu")).toBe(true);
    // The stored copy holds no usable key bytes.
    const roh = JSON.parse(new TextDecoder().decode(await p.speicher.lesen("ablage", "passkey"))) as object;
    expect(Object.keys(roh).sort()).toEqual(["huelle", "id", "iv", "salz", "v"]);
  });

  it("falsches Geheimnis, Abbruch, Entfernen und Löschen", async () => {
    const { p, abfragen } = plattform();
    const t = tresor(p);
    await t.einrichten("pw");
    await t.passkeyEinrichten("pw");
    abfragen.mockResolvedValueOnce(new Uint8Array(32));
    expect(await tresor(p).entsperrenMitPasskey()).toBe(false);
    const a = new AbortController();
    a.abort();
    expect(await tresor(p).entsperrenMitPasskey(a.signal)).toBe(false);
    await t.passkeyEntfernen();
    expect(await tresor(p).entsperrenMitPasskey()).toBe(false);
    await t.passkeyEinrichten("pw");
    await t.loeschen();
    expect(await t.passkeyEingerichtet()).toBe(false);
  });

  it("Gerät ohne PRF: nicht unterstützt, nichts gespeichert", async () => {
    const { p } = plattform(false);
    const t = tresor(p);
    await t.einrichten("pw");
    expect(await t.passkeyEinrichten("pw")).toBe("nicht_unterstuetzt");
    expect(await t.passkeyEingerichtet()).toBe(false);
  });
});

describe("WebAuthn-Aufruf", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("verlangt Nutzerprüfung, nennt keinen Benutzernamen und holt PRF notfalls nach", async () => {
    const ergebnis = (prf: object) => ({ rawId: new Uint8Array([9]).buffer, getClientExtensionResults: () => ({ prf }) });
    const create = vi.fn((_o: CredentialCreationOptions) => Promise.resolve(ergebnis({ enabled: true })));
    const get = vi.fn((_o: CredentialRequestOptions) =>
      Promise.resolve(ergebnis({ results: { first: new Uint8Array(32).fill(3).buffer } })),
    );
    vi.stubGlobal("location", { hostname: "chat.example" });
    vi.stubGlobal("navigator", { credentials: { create, get } });
    const k = await new WebPasskey().anlegen();
    expect(k?.geheimnis).toEqual(new Uint8Array(32).fill(3));
    const o = create.mock.calls[0]![0].publicKey!;
    expect(o.authenticatorSelection?.userVerification).toBe("required");
    expect(o.user.name).toBe("mmd. chat");
    const q = get.mock.calls[0]![0].publicKey!;
    expect(q).toMatchObject({ rpId: "chat.example", userVerification: "required" });
    create.mockResolvedValueOnce(ergebnis({ enabled: false }));
    expect(await new WebPasskey().anlegen()).toBeUndefined();
  });
});

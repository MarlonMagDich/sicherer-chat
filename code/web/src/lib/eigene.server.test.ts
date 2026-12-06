// Own devices from the server are checked before they join a new contact chat (BA-13 PA-06).
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { ausB64, b64 } from "./bytes";
import { serverStarten, type Testserver } from "./testserver";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

describe("PA-06: eigene Geräte vom Server", () => {
  it("ein fremdes Gerät in der eigenen Geräteliste wird nicht in den Kontakt-Chat aufgenommen", async () => {
    const ida = await s.client("ida");
    const jan = await s.client("jan");
    const mallory = await s.client("mallory");
    const echt = ida.api.geraeteAbrufen.bind(ida.api);
    vi.spyOn(ida.api, "geraeteAbrufen").mockImplementation(async (name: string) =>
      name === "ida" ? [...(await echt("ida").catch(() => [])), ...(await echt("mallory"))] : echt(name),
    );
    const k = await ida.beziehungen.aufbauen("jan", "name");
    const identitaeten = ida.kb.mitglieder(ausB64(k.gruppe)).map((m) => b64(m.identitaet));
    expect(identitaeten).not.toContain(b64(mallory.kb.identitaet()));
    expect(new Set(identitaeten)).toEqual(new Set([b64(ida.kb.identitaet()), b64(jan.kb.identitaet())]));
  });
});

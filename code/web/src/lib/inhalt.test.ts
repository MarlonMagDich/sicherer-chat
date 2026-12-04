import { describe, expect, it } from "vitest";
import { inhaltKodieren, inhaltLesen, MAX_TEXT, regelUebernehmen, type Chat } from "./inhalt";

const roh = (o: unknown) => new TextEncoder().encode(JSON.stringify(o));

describe("inhalt", () => {
  it("round trip text and rule", () => {
    const t = { v: 1, art: "text", id: "a", zeit: 1, text: "Hallo" } as const;
    expect(inhaltLesen(inhaltKodieren(t))).toEqual(t);
    const r = { v: 1, art: "regel", id: "b", zeit: 2, regel: null } as const;
    expect(inhaltLesen(inhaltKodieren(r))).toEqual(r);
  });

  it("rejects malformed or unknown content", () => {
    expect(inhaltLesen(new Uint8Array([0xff]))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 2, art: "text", id: "a", zeit: 1, text: "x" }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "text", id: "a", zeit: 1, text: "x".repeat(MAX_TEXT + 1) }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "unbekannt", id: "a", zeit: 1 }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "regel", id: "a", zeit: 1, regel: { nachAnsehen: -1, ungesehen: 0 } }))).toBeUndefined();
  });

  it("rule: last writer wins", () => {
    const c = { regel: { regel: null, zeit: 5, id: "m" } } as Chat;
    expect(regelUebernehmen(c, { regel: null, zeit: 4, id: "z" })).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: 5, id: "a" })).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: 5, id: "n" })).toBe(true);
  });
});

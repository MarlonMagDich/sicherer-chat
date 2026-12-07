import { describe, expect, it } from "vitest";
import { b64 } from "./bytes";
import { inhaltKodieren, inhaltLesen, MAX_TEXT, MAX_VORLAUF, regelUebernehmen, type Chat } from "./inhalt";

const roh = (o: unknown) => new TextEncoder().encode(JSON.stringify(o));
const ID = b64(new Uint8Array(16).fill(1));

describe("inhalt", () => {
  it("round trip text and rule", () => {
    const t = { v: 1, art: "text", id: ID, zeit: 1, text: "Hallo" } as const;
    expect(inhaltLesen(inhaltKodieren(t))).toEqual(t);
    const r = { v: 1, art: "regel", id: ID, zeit: 2, regel: null } as const;
    expect(inhaltLesen(inhaltKodieren(r))).toEqual(r);
  });

  it("rejects malformed or unknown content", () => {
    expect(inhaltLesen(new Uint8Array([0xff]))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 2, art: "text", id: ID, zeit: 1, text: "x" }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "text", id: ID, zeit: 1, text: "x".repeat(MAX_TEXT + 1) }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "unbekannt", id: ID, zeit: 1 }))).toBeUndefined();
    expect(inhaltLesen(roh({ v: 1, art: "regel", id: ID, zeit: 1, regel: { nachAnsehen: -1, ungesehen: 0 } }))).toBeUndefined();
  });

  it("PC-04: id must be 16 bytes base64url, time finite", () => {
    const text = (id: unknown, zeit: unknown) => inhaltLesen(roh({ v: 1, art: "text", id, zeit, text: "x" }));
    expect(text(ID, 1)).toBeDefined();
    for (const id of ["a", ID + "A", ID.slice(0, 21) + "B", ID.slice(0, 21) + "=", 5]) expect(text(id, 1)).toBeUndefined();
    for (const zeit of [-1, "1", null]) expect(text(ID, zeit)).toBeUndefined();
    // JSON has no Infinity: 1e400 parses to it.
    const unendlich = new TextEncoder().encode(`{"v":1,"art":"regel","id":"${ID}","zeit":1e400,"regel":null}`);
    expect(inhaltLesen(unendlich)).toBeUndefined();
  });

  it("rule: last writer wins", () => {
    const c = { regel: { regel: null, zeit: 5, id: "m" } } as Chat;
    expect(regelUebernehmen(c, { regel: null, zeit: 4, id: "z" }, 10)).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: 5, id: "a" }, 10)).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: 5, id: "n" }, 10)).toBe(true);
  });

  it("PC-04: rule from a clock more than 5 minutes ahead is refused and does not lock", () => {
    const jetzt = 1_000_000_000;
    const c = { regel: { regel: null, zeit: jetzt, id: "m" } } as Chat;
    expect(regelUebernehmen(c, { regel: null, zeit: Number.MAX_VALUE, id: "z" }, jetzt)).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: jetzt + MAX_VORLAUF + 1, id: "z" }, jetzt)).toBe(false);
    expect(regelUebernehmen(c, { regel: null, zeit: jetzt + MAX_VORLAUF, id: "z" }, jetzt)).toBe(true);
    // Stored before the check: a far-future rule no longer blocks a newer one.
    c.regel = { regel: null, zeit: Number.MAX_VALUE, id: "z" };
    expect(regelUebernehmen(c, { regel: null, zeit: jetzt + 1, id: "a" }, jetzt)).toBe(true);
  });
});

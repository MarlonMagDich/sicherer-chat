// Registration invites against the local server (BA-16 T09/T10, AE-02): codes stay on the
// creating device, the list comes from the server, revoking removes both.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ApiFehler } from "./api";
import { serverStarten, type Testserver } from "./testserver";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

describe("Einladungen zurückziehen", () => {
  it("listet offene Einladungen mit Code, zieht sie zurück, Fremde können es nicht", async () => {
    const anna = await s.client("annaeinl");
    const ben = await s.client("beneinl");
    const e1 = await anna.einladungErstellen();
    const e2 = await anna.einladungErstellen();

    const liste = await anna.offeneEinladungen();
    expect(liste.einladungen.map((e) => [e.id, e.code]).sort()).toEqual([[e1.id, e1.code], [e2.id, e2.code]].sort());
    expect(anna.daten?.einladungen).toEqual({ [e1.id]: e1.code, [e2.id]: e2.code });
    expect((await ben.offeneEinladungen()).einladungen).toEqual([]);

    await expect(ben.einladungZurueckziehen(e1.id)).rejects.toSatisfy(
      (f) => f instanceof ApiFehler && f.code === "nicht_gefunden",
    );
    await anna.einladungZurueckziehen(e1.id);
    expect(anna.daten?.einladungen).toEqual({ [e2.id]: e2.code });
    expect((await anna.offeneEinladungen()).einladungen.map((e) => e.id)).toEqual([e2.id]);
  });
});

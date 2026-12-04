import { describe, expect, it } from "vitest";
import { abgelaufen, loeschzeit, regelGueltig, regelText, restText, STANDARD_REGEL } from "./selbstloeschen";

const STD = 3600_000;
const TAG = 24 * STD;
const t0 = Date.UTC(2026, 11, 4, 12);

describe("Selbstlöschen (D-02)", () => {
  it("Standard: 1 Tag nach dem Ansehen, 4 Tage ungesehen", () => {
    expect(STANDARD_REGEL).toEqual({ nachAnsehen: TAG, ungesehen: 4 * TAG });
    const ungesehen = { empfangen: t0 };
    expect(loeschzeit(ungesehen, STANDARD_REGEL)).toBe(t0 + 4 * TAG);
    expect(abgelaufen(ungesehen, STANDARD_REGEL, t0 + 4 * TAG - 1)).toBe(false);
    expect(abgelaufen(ungesehen, STANDARD_REGEL, t0 + 4 * TAG)).toBe(true);
    // Viewed after 3 days: one more day from then (not from arrival).
    const gesehen = { empfangen: t0, angesehen: t0 + 3 * TAG };
    expect(abgelaufen(gesehen, STANDARD_REGEL, t0 + 4 * TAG - 1)).toBe(false);
    expect(abgelaufen(gesehen, STANDARD_REGEL, t0 + 4 * TAG)).toBe(true);
    // Own copy: viewed at send.
    expect(loeschzeit({ empfangen: t0, angesehen: t0 }, STANDARD_REGEL)).toBe(t0 + TAG);
  });

  it("Eigene Regel, Grenzen und Texte", () => {
    const r = { nachAnsehen: 6 * STD, ungesehen: 2 * TAG };
    expect(abgelaufen({ empfangen: t0, angesehen: t0 }, r, t0 + 6 * STD)).toBe(true);
    expect(regelGueltig(r)).toBe(true);
    expect(regelGueltig({ nachAnsehen: 0, ungesehen: TAG })).toBe(false);
    expect(regelGueltig({ nachAnsehen: TAG, ungesehen: 31 * TAG })).toBe(false);
    expect(regelText(STANDARD_REGEL)).toBe("1 Tag nach dem Lesen\u00a0· 4 Tage ungelesen");
    expect(restText(3 * STD)).toBe("löscht sich in 3 Std.");
    expect(restText(2.5 * STD)).toBe("löscht sich in 3 Std.");
    expect(restText(10 * 60_000)).toBe("löscht sich in 10 Min.");
    expect(restText(3 * TAG)).toBe("löscht sich in 3 Tagen");
    expect(restText(0)).toBe("löscht sich gleich");
  });
});

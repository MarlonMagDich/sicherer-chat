import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import type { Konto } from "./konto";
import { Inaktivitaet, type Uhr } from "./sperre";
import { einladungAusHash, zustandErstellen } from "./zustand";

/** Minimal account double: tracks lock calls and what stays reachable. */
function kontoAttrappe(eingerichtet: boolean) {
  const k = {
    offen: false,
    daten: undefined as { name: string; einstellungen: { sperrMinuten: number } } | undefined,
    gesperrt: 0,
    eingerichtet: async () => eingerichtet,
    verbunden: 0,
    verbindungStarten() {
      k.verbunden++;
    },
    sperren() {
      k.gesperrt++;
      k.offen = false;
      k.daten = undefined;
    },
    oeffnen() {
      k.offen = true;
      k.daten = { name: "alice", einstellungen: { sperrMinuten: 15 } };
    },
  };
  return k;
}

class TestUhr implements Uhr {
  t = 1_000_000;
  f: (() => void) | undefined;
  jetzt = () => this.t;
  intervall = (f: () => void) => {
    this.f = f;
    return () => (this.f = undefined);
  };
}

describe("app state", () => {
  it("start view depends on a stored account and invite links", async () => {
    const neu = zustandErstellen(kontoAttrappe(false) as unknown as Konto, new EventTarget());
    await neu.starten("");
    expect(get(neu.ansicht)).toBe("start");
    await neu.starten("#einladung=abcd-1234");
    expect(get(neu.ansicht)).toBe("registrieren");
    expect(get(neu.einladung)).toBe("abcd-1234");
    const alt = zustandErstellen(kontoAttrappe(true) as unknown as Konto, new EventTarget());
    await alt.starten("#einladung=abcd");
    expect(get(alt.ansicht)).toBe("gesperrt");
  });

  it("lock wipes the account and leaves no unlocked view reachable", async () => {
    const k = kontoAttrappe(true);
    const z = zustandErstellen(k as unknown as Konto, new EventTarget());
    await z.starten();
    z.zeigen("einstellungen");
    expect(get(z.ansicht)).toBe("gesperrt");
    k.oeffnen();
    z.entsperrt();
    expect(get(z.ansicht)).toBe("uebersicht");
    expect(get(z.name)).toBe("alice");
    z.zeigen("einstellungen");
    expect(get(z.ansicht)).toBe("einstellungen");
    z.sperren();
    expect(k.gesperrt).toBe(1);
    expect(k.daten).toBeUndefined();
    expect(get(z.name)).toBeUndefined();
    expect(get(z.ansicht)).toBe("gesperrt");
    z.zeigen("uebersicht");
    expect(get(z.ansicht)).toBe("gesperrt");
  });

  it("contact links open the contacts view after unlock", async () => {
    const k = kontoAttrappe(true);
    const z = zustandErstellen(k as unknown as Konto, new EventTarget());
    await z.starten("#kontakt=abcd-efgh");
    expect(get(z.ansicht)).toBe("gesperrt");
    expect(get(z.kontaktcode)).toBe("abcd-efgh");
    k.oeffnen();
    z.entsperrt();
    expect(get(z.ansicht)).toBe("kontakte");
    expect(k.verbunden).toBe(1);
    expect(einladungAusHash("#kontakt=x%2Dy", "kontakt")).toBe("x-y");
  });

  it("parses invite links", () => {
    expect(einladungAusHash("#einladung=ab%2Dcd")).toBe("ab-cd");
    expect(einladungAusHash("#x=1&einladung=q")).toBe("q");
    expect(einladungAusHash("#andere=1")).toBe("");
  });
});

describe("auto-lock", () => {
  it("locks after the configured inactivity, activity resets, 0 = never", () => {
    const uhr = new TestUhr();
    const ziel = new EventTarget();
    let gesperrt = 0;
    const s = new Inaktivitaet(15, () => gesperrt++, ziel, uhr);
    s.starten();
    uhr.t += 14 * 60_000;
    uhr.f?.();
    expect(gesperrt).toBe(0);
    ziel.dispatchEvent(new Event("pointerdown"));
    uhr.t += 14 * 60_000;
    uhr.f?.();
    expect(gesperrt).toBe(0);
    uhr.t += 60_000;
    ziel.dispatchEvent(new Event("visibilitychange"));
    expect(gesperrt).toBe(1);
    expect(uhr.f).toBeUndefined(); // stopped after locking

    s.setzen(0);
    s.starten();
    uhr.t += 24 * 3600_000;
    s.jetztPruefen();
    expect(gesperrt).toBe(1);
    s.stoppen();
  });
});

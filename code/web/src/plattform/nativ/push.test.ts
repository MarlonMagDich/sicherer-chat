import { describe, expect, it } from "vitest";
import { NativPush } from "./push";

function fake(erlaubnis: string, antwort: "token" | "fehler") {
  const hoerer: Record<string, (x: { value: string }) => void> = {};
  let entfernt = 0;
  const p = {
    checkPermissions: async () => ({ receive: erlaubnis }),
    requestPermissions: async () => ({ receive: erlaubnis === "prompt" ? "granted" : erlaubnis }),
    addListener: async (name: string, f: (x: { value: string }) => void) => {
      hoerer[name] = f;
      return { remove: async () => void entfernt++ };
    },
    register: async () => {
      if (antwort === "token") hoerer.registration({ value: "fcm-token-1" });
      else hoerer.registrationError({ value: "" });
    },
    unregister: async () => undefined,
  };
  return { p: p as never, entfernt: () => entfernt };
}

describe("native push (FCM)", () => {
  it("asks once, returns the FCM token and removes its listeners", async () => {
    const f = fake("prompt", "token");
    const push = new NativPush(f.p);
    expect(push.art).toBe("fcm");
    expect(await push.abonnieren()).toEqual({ art: "fcm", ziel: "fcm-token-1" });
    expect(push.erlaubnis()).toBe("erlaubt");
    expect(f.entfernt()).toBe(2);
  });

  it("refused permission or failed registration gives null", async () => {
    const nein = new NativPush(fake("denied", "token").p);
    expect(await nein.abonnieren()).toBeNull();
    expect(nein.erlaubnis()).toBe("verweigert");
    expect(await new NativPush(fake("granted", "fehler").p).abonnieren()).toBeNull();
  });
});

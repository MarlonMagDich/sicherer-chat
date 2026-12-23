// Service worker push (BA-09, D-22): whatever a push carries, only „Neue Nachricht“ is shown.
import { describe, expect, it, vi } from "vitest";

describe("Service Worker Push", () => {
  it("zeigt nur „Neue Nachricht“, nie Inhalt aus der Push-Nachricht", async () => {
    const handler: Record<string, (e: unknown) => void> = {};
    const showNotification = vi.fn(() => Promise.resolve());
    vi.stubGlobal("self", {
      addEventListener: (typ: string, f: (e: unknown) => void) => (handler[typ] = f),
      registration: { showNotification },
      location: { origin: "https://chat.example" },
      skipWaiting: () => Promise.resolve(),
      clients: { claim: () => Promise.resolve() },
    });
    await import("./sw");
    let warten: Promise<unknown> = Promise.resolve();
    const fremd = { text: () => "Geheim von Mallory", json: () => ({ text: "Geheim" }) };
    handler.push({ data: fremd, waitUntil: (p: Promise<unknown>) => (warten = p) });
    await warten;
    expect(showNotification).toHaveBeenCalledOnce();
    const [titel, optionen] = showNotification.mock.calls[0] as unknown as [string, NotificationOptions];
    expect(titel).toBe("Sicherer Chat");
    expect(optionen.body).toBe("Neue Nachricht");
    expect(JSON.stringify(optionen)).not.toContain("Geheim");
    vi.unstubAllGlobals();
  });
});

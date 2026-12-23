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

describe("Service Worker: Tippen auf die Benachrichtigung (AE-23)", () => {
  async function tippen(fenster: { url: string; postMessage: unknown; focus: unknown }[], data: unknown = null) {
    vi.resetModules();
    const handler: Record<string, (e: unknown) => void> = {};
    const openWindow = vi.fn(() => Promise.resolve());
    vi.stubGlobal("self", {
      addEventListener: (typ: string, f: (e: unknown) => void) => (handler[typ] = f),
      location: { origin: "https://chat.example" },
      clients: { matchAll: () => Promise.resolve(fenster), openWindow },
    });
    await import("./sw");
    let warten: Promise<unknown> = Promise.resolve();
    const close = vi.fn();
    handler.notificationclick!({ notification: { close, data }, waitUntil: (p: Promise<unknown>) => (warten = p) });
    await warten.catch(() => undefined);
    vi.unstubAllGlobals();
    expect(close).toHaveBeenCalledOnce();
    return openWindow;
  }

  it("offenes Fenster: neu laden und nach vorn holen, kein zweites Fenster", async () => {
    const postMessage = vi.fn();
    const focus = vi.fn(() => Promise.reject(new Error("not allowed")));
    const fremd = { url: "https://anders.example/", postMessage: vi.fn(), focus: vi.fn() };
    const oeffnen = await tippen([fremd, { url: "https://chat.example/", postMessage, focus }]);
    expect(postMessage).toHaveBeenCalledExactlyOnceWith({ art: "neu_laden", chat: null });
    expect(focus).toHaveBeenCalledOnce();
    expect(fremd.postMessage).not.toHaveBeenCalled();
    expect(oeffnen).not.toHaveBeenCalled();
  });

  it("nennt den Chat, wenn die Benachrichtigung ihn kennt; ohne Fenster wird die App geöffnet", async () => {
    const postMessage = vi.fn();
    await tippen([{ url: "https://chat.example/", postMessage, focus: () => Promise.resolve() }], { chat: "abc" });
    expect(postMessage).toHaveBeenCalledWith({ art: "neu_laden", chat: "abc" });
    expect(await tippen([])).toHaveBeenCalledExactlyOnceWith("/");
  });
});

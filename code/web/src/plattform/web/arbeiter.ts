// Service worker of the web build (BA-10, PC-11): registration and request/answer messaging over
// a MessageChannel. The worker itself is sw.ts; lib/aktualisierung.ts only uses this interface.
import type { Arbeiter } from "../typen";

export class WebArbeiter implements Arbeiter {
  constructor(private readonly skript = "/sw.js") {}

  verfuegbar(): boolean {
    return typeof navigator !== "undefined" && "serviceWorker" in navigator;
  }

  registrieren(): void {
    if (this.verfuegbar()) void navigator.serviceWorker.register(this.skript, { scope: "/" });
  }

  async auftrag<T>(nachricht: unknown): Promise<T> {
    const reg = await navigator.serviceWorker.ready;
    const sw = reg.active;
    if (!sw) throw new Error("no active service worker");
    const kanal = new MessageChannel();
    const antwort = new Promise<T>((ok) => {
      kanal.port1.onmessage = (e) => ok(e.data as T);
    });
    sw.postMessage(nachricht, [kanal.port2]);
    return antwort;
  }
}

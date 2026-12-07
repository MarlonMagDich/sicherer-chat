// Web Push (BA-09, D-22): subscription with the server's VAPID key; pushes arrive without
// payload and the service worker (sw.ts) shows only „Neue Nachricht“.
import type { Push, PushAbo } from "../typen";

export class WebPush implements Push {
  readonly art = "webpush";

  verfuegbar(): boolean {
    return (
      typeof navigator !== "undefined" &&
      "serviceWorker" in navigator &&
      "PushManager" in globalThis &&
      "Notification" in globalThis
    );
  }

  erlaubnis(): "erlaubt" | "verweigert" | "offen" {
    if (!this.verfuegbar()) return "verweigert";
    return Notification.permission === "granted" ? "erlaubt" : Notification.permission === "denied" ? "verweigert" : "offen";
  }

  async erlaubnisAnfragen(): Promise<"erlaubt" | "verweigert" | "offen"> {
    if (!this.verfuegbar()) return "verweigert";
    if (Notification.permission === "default") await Notification.requestPermission();
    return this.erlaubnis();
  }

  async abonnieren(serverSchluessel: Uint8Array<ArrayBuffer>): Promise<PushAbo | null> {
    if (!this.verfuegbar()) return null;
    if ((await Notification.requestPermission()) !== "granted") return null;
    const reg = await navigator.serviceWorker.ready;
    let abo = await reg.pushManager.getSubscription();
    // A subscription made with another server key cannot be reused.
    const alt = abo?.options.applicationServerKey;
    if (abo && alt && !gleich(new Uint8Array(alt), serverSchluessel)) {
      await abo.unsubscribe();
      abo = null;
    }
    abo ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: serverSchluessel });
    return { art: "webpush", ziel: abo.endpoint };
  }

  async abbestellen(): Promise<void> {
    if (!this.verfuegbar()) return;
    const reg = await navigator.serviceWorker.getRegistration();
    await (await reg?.pushManager.getSubscription())?.unsubscribe();
  }
}

function gleich(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

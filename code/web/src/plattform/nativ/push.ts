// Native push (BA-14, D-22): FCM registration token via @capacitor/push-notifications. The
// server sends data messages without content; the app's own FCM service (WeckDienst.java)
// shows only „Neue Nachricht“.
import { PushNotifications } from "@capacitor/push-notifications";
import type { Push, PushAbo } from "../typen";

const FRIST_MS = 20_000;

type Erlaubnis = "erlaubt" | "verweigert" | "offen";

function alsErlaubnis(s: string): Erlaubnis {
  return s === "granted" ? "erlaubt" : s === "denied" ? "verweigert" : "offen";
}

export class NativPush implements Push {
  readonly art = "fcm";
  private stand: Erlaubnis = "offen";

  constructor(private plugin: typeof PushNotifications = PushNotifications) {
    // `erlaubnis()` is synchronous; the cached state is ready long before the first unlock.
    void plugin
      .checkPermissions()
      .then((p) => (this.stand = alsErlaubnis(p.receive)))
      .catch(() => undefined);
  }

  verfuegbar(): boolean {
    return true;
  }

  erlaubnis(): Erlaubnis {
    return this.stand;
  }

  async erlaubnisAnfragen(): Promise<Erlaubnis> {
    let p = await this.plugin.checkPermissions();
    if (p.receive !== "granted" && p.receive !== "denied") p = await this.plugin.requestPermissions();
    this.stand = alsErlaubnis(p.receive);
    return this.stand;
  }

  async abonnieren(): Promise<PushAbo | null> {
    let p = await this.plugin.checkPermissions();
    if (p.receive !== "granted" && p.receive !== "denied") p = await this.plugin.requestPermissions();
    this.stand = alsErlaubnis(p.receive);
    if (this.stand !== "erlaubt") return null;
    const token = await this.token().catch(() => null);
    return token ? { art: this.art, ziel: token } : null;
  }

  private async token(): Promise<string> {
    const weg: Array<{ remove: () => Promise<void> }> = [];
    try {
      return await new Promise<string>((ok, fehler) => {
        const uhr = setTimeout(() => fehler(new Error("keine Antwort")), FRIST_MS);
        void Promise.all([
          this.plugin.addListener("registration", (t) => {
            clearTimeout(uhr);
            ok(t.value);
          }),
          this.plugin.addListener("registrationError", () => {
            clearTimeout(uhr);
            fehler(new Error("Registrierung fehlgeschlagen"));
          }),
        ])
          .then((h) => {
            weg.push(...h);
            return this.plugin.register();
          })
          .catch(fehler);
      });
    } finally {
      for (const h of weg) await h.remove().catch(() => undefined);
    }
  }

  async abbestellen(): Promise<void> {
    await this.plugin.unregister();
  }
}

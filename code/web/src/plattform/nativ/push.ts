// Native push: filled in by BA-14 T04 (FCM). Until then push is unavailable in the app.
import type { Push, PushAbo } from "../typen";

export class NativPush implements Push {
  verfuegbar(): boolean {
    return false;
  }

  erlaubnis(): "erlaubt" | "verweigert" | "offen" {
    return "verweigert";
  }

  async abonnieren(): Promise<PushAbo | null> {
    return null;
  }

  async abbestellen(): Promise<void> {}
}

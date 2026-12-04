// Web Push stub: detection only; subscription follows with BA-09 (payload-free, D-22).
import type { Push } from "../typen";

export class WebPush implements Push {
  verfuegbar(): boolean {
    return typeof navigator !== "undefined" && "serviceWorker" in navigator && "PushManager" in globalThis;
  }

  async abonnieren(): Promise<string | null> {
    return null;
  }

  async abbestellen(): Promise<void> {}
}

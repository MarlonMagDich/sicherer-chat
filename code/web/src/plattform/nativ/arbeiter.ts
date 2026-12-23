// Apps have no service worker: the store signature pins the bundled web build (D-16).
import type { Arbeiter } from "../typen";

export class NativArbeiter implements Arbeiter {
  verfuegbar(): boolean {
    return false;
  }

  registrieren(): void {}

  auftrag<T>(): Promise<T> {
    return Promise.reject(new Error("kein Service Worker in der App"));
  }

  beiNachricht(): () => void {
    return () => undefined;
  }
}

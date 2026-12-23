// Picks the platform implementation once: the native implementation (`nativ/`, BA-14 Android,
// BA-15 iOS) inside a Capacitor app shell, the web implementation everywhere else.
import { nativPlattform } from "./nativ";
import type { Plattform } from "./typen";
import { WebArbeiter } from "./web/arbeiter";
import { WebKamera } from "./web/kamera";
import { WebPasskey } from "./web/passkey";
import { WebPush } from "./web/push";
import { WebSchluesselablage } from "./web/schluesselablage";
import { IdbSpeicher } from "./web/speicher";

export type * from "./typen";

export interface Umgebung {
  /** True inside a Capacitor app shell. */
  nativ: boolean;
}

let nativFabrik: (() => Plattform) | undefined = () => nativPlattform();
let gewaehlt: Plattform | undefined;

export function nativRegistrieren(fabrik: () => Plattform): void {
  nativFabrik = fabrik;
  gewaehlt = undefined;
}

export function webPlattform(idb?: IDBFactory): Plattform {
  const speicher = new IdbSpeicher(idb);
  return {
    art: "web",
    speicher,
    schluesselablage: new WebSchluesselablage(speicher),
    passkey: new WebPasskey(),
    push: new WebPush(),
    kamera: new WebKamera(),
    arbeiter: new WebArbeiter(),
  };
}

export function waehlen(u: Umgebung, nativ: (() => Plattform) | null = nativFabrik ?? null): Plattform {
  return u.nativ && nativ ? nativ() : webPlattform();
}

export function erkennen(): Umgebung {
  const c = (globalThis as { Capacitor?: { isNativePlatform?: () => boolean } }).Capacitor;
  return { nativ: c?.isNativePlatform?.() === true };
}

/** The platform of this run (chosen on first use). */
export function plattform(): Plattform {
  gewaehlt ??= waehlen(erkennen());
  return gewaehlt;
}

/** Tests only: replaces the chosen platform. */
export function plattformSetzen(p: Plattform | undefined): void {
  gewaehlt = p;
}

// Picks the platform implementation once. The native slot is filled by the Capacitor app
// sections (BA-14 Android, BA-15 iOS) via `nativRegistrieren`; until then every environment,
// including a native shell, gets the web implementation.
import type { Plattform } from "./typen";
import { WebArbeiter } from "./web/arbeiter";
import { WebKamera } from "./web/kamera";
import { WebPush } from "./web/push";
import { WebSchluesselablage } from "./web/schluesselablage";
import { IdbSpeicher } from "./web/speicher";

export type * from "./typen";

export interface Umgebung {
  /** True inside a Capacitor app shell. */
  nativ: boolean;
}

let nativFabrik: (() => Plattform) | undefined;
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
    push: new WebPush(),
    kamera: new WebKamera(),
    arbeiter: new WebArbeiter(),
  };
}

export function waehlen(u: Umgebung, nativ = nativFabrik): Plattform {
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

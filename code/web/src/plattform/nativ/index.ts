// Native platform of the Capacitor apps (BA-14 Android; BA-15 iOS reuses it).
import type { Plattform } from "../typen";
import { WebSchluesselablage } from "../web/schluesselablage";
import { IdbSpeicher } from "../web/speicher";
import { NativArbeiter } from "./arbeiter";
import { bildschirmPlugin, schluesselablagePlugin, type SchluesselablagePlugin } from "./bruecke";
import { NativKamera } from "./kamera";
import { NativPush } from "./push";
import { VersiegelterSpeicher } from "./speicher";

export function nativPlattform(idb?: IDBFactory, siegel: SchluesselablagePlugin = schluesselablagePlugin): Plattform {
  const speicher = new VersiegelterSpeicher(new IdbSpeicher(idb), siegel);
  return {
    art: "nativ",
    speicher,
    schluesselablage: new WebSchluesselablage(speicher),
    push: new NativPush(),
    kamera: new NativKamera(),
    arbeiter: new NativArbeiter(),
    bildschirm: {
      an: async () => (await bildschirmPlugin.stand()).an,
      setzen: (an) => bildschirmPlugin.schutz({ an }),
    },
  };
}

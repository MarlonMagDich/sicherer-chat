// Own devices as leaves of every chat (BA-09, R-11) – split out of kontogruppe.ts (T-18).
// `geraeteAbgleichen` compares the server's device list with the own leaves of each chat and
// commits Remove for devices that are gone and Add for devices that are missing (Welcome
// frame `eigen`, secret = mailbox id). Both are ordinary ordered commits, so concurrent runs
// on two devices converge.
import { ApiFehler } from "./api";
import { ausB64, b64 } from "./bytes";
import { gleich, rahmenKodieren } from "./beziehung";
import { eigenePakete } from "./eigeneswelcome";
import { Gruppenverwaltung } from "./gruppen";

const WIEDERHOLUNGEN = 5;

export abstract class Geraeteabgleich extends Gruppenverwaltung {
  /** Group ids of every chat this device takes part in. */
  abstract alleChats(): Promise<string[]>;
  /** Own MLS device id (base64url). */
  abstract geraetId(): Promise<string>;

  /**
   * Brings every chat in line with the server's device list (MLS ids of all own devices incl.
   * this one): Remove for leaves of devices that are gone, Add for devices that are missing.
   * Returns the chats that still miss a device (its key packages are not there yet).
   */
  async geraeteAbgleichen(geraete?: string[]): Promise<string[]> {
    const ids = geraete ?? (await this.u.eigeneGeraete?.());
    if (!ids) return [];
    const offen: string[] = [];
    for (const gruppe of await this.alleChats()) {
      try {
        if (!(await this.mitgliedschaftAbgleichen(gruppe, new Set(ids)))) offen.push(gruppe);
      } catch {
        offen.push(gruppe);
      }
    }
    return offen;
  }

  /** One chat; true when its own leaves match `ids`. */
  private mitgliedschaftAbgleichen(gruppe: string, ids: Set<string>): Promise<boolean> {
    return this.reihe(async () => {
      const { k } = this.u;
      const c = await this.chat(gruppe);
      const g = ausB64(gruppe);
      for (let versuch = 0; versuch < WIEDERHOLUNGEN; versuch++) {
        await this.abholenJetzt(gruppe);
        if (c.beendet || c.gestoert) return true;
        if (c.offenerCommit) {
          if ((await this.commitJetzt(c)) === "offen") throw new ApiFehler("netzwerk", 0);
          continue;
        }
        const t = await this.teilnahme(gruppe);
        if (t.gruppe?.verlassen) return true;
        const selbst = await k.rufen("identitaet");
        const ich = await this.geraetId();
        const eigene = (await k.rufen("mitglieder", g)).filter((m) => gleich(m.identitaet, selbst));
        const weg = eigene.filter((m) => !ids.has(b64(m.geraetId)) && b64(m.geraetId) !== ich).map((m) => m.index);
        const vorhanden = new Set(eigene.map((m) => b64(m.geraetId)));
        const fehlend = [...ids].filter((id) => !vorhanden.has(id));
        let r;
        if (weg.length) {
          r = await this.commitJetzt(c, async () => ({ ausgang: await k.rufen("entfernen", g, weg) }));
        } else if (fehlend.length) {
          const neu = await eigenePakete(this.u, fehlend, selbst);
          if (!neu.length) return false;
          r = await this.commitJetzt(c, async () => {
            const ausgang = await k.rufen(
              "hinzufuegen",
              g,
              neu.map((x) => x.paket),
            );
            if (!ausgang.welcome) throw new Error("kein Welcome");
            const rahmen = rahmenKodieren({ weg: "eigen", geheimnis: ausB64(t.postfach.id), welcome: ausgang.welcome });
            const umschlaege = [];
            for (const x of neu) {
              const daten = await k.rufen("verschliessen", x.ausweis, selbst, 1, rahmen);
              umschlaege.push({ postfach: b64(x.postfach), daten: b64(daten) });
            }
            return { ausgang, umschlaege };
          });
        } else {
          return true;
        }
        if (r === "offen") throw new ApiFehler("netzwerk", 0);
      }
      return false;
    });
  }
}

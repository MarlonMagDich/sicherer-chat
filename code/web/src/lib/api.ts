// REST + WebSocket client of the chat server (crates/server). Binary values travel as
// base64url. The base URL is configurable so the Capacitor apps (BA-14/15) can talk to
// https://chat.marlonmagdich.de while the web build uses its own origin.
import type { Hybrid } from "../kern";
import type { PushAbo } from "../plattform/typen";
import { ausB64, b64 } from "./bytes";

/** German texts for the server's stable error codes (`{"fehler": code}`). */
export const FEHLERTEXTE: Record<string, string> = {
  ungueltig: "Die Anfrage war ungültig.",
  nicht_angemeldet: "Die Anmeldung ist abgelaufen. Bitte erneut entsperren.",
  nicht_gefunden: "Nicht gefunden.",
  name_vergeben: "Dieser Benutzername ist schon vergeben.",
  epoche_veraltet: "Der Chat hat sich inzwischen geändert. Bitte erneut versuchen.",
  zu_viele_anfragen: "Zu viele Anfragen. Bitte warte etwas und versuche es dann erneut.",
  zu_gross: "Die Daten sind zu groß.",
  speicher_voll: "Der Server hat gerade keinen Speicherplatz frei. Versuche es später erneut.",
  intern: "Auf dem Server ist ein Fehler aufgetreten. Bitte später erneut versuchen.",
  anmeldung_fehlgeschlagen: "Die Anmeldung am Server ist fehlgeschlagen.",
  signatur_ungueltig: "Die Anmeldung konnte nicht bestätigt werden. Bitte erneut versuchen.",
  einladung_ungueltig: "Der Einladungscode ist ungültig, abgelaufen oder schon benutzt.",
  einladungen_aufgebraucht: "Du hast schon die höchste Zahl offener Einladungen erstellt.",
  code_ungueltig: "Der Code ist ungültig oder abgelaufen.",
  kontaktcodes_aufgebraucht: "Du hast schon zu viele offene Kontaktcodes.",
  postfach_existiert: "Dieses Postfach gibt es schon.",
  zu_viele_schluesselpakete: "Es liegen schon genug Schlüssel auf dem Server.",
  netzwerk: "Der Server ist nicht erreichbar. Bitte prüfe deine Verbindung.",
  geraet_abgelehnt: "Das Gerät konnte nicht hinzugefügt werden. Bitte starte die Kopplung neu.",
  geraete_max: "Dein Konto hat schon die höchste Zahl an Geräten.",
  kanal_belegt: "Dieser Kopplungscode wurde schon benutzt. Bitte zeige auf dem neuen Gerät einen neuen Code an.",
  eigenes_geraet: "Dieses Gerät kannst du hier nicht entfernen.",
};

export function fehlertext(code: string): string {
  return FEHLERTEXTE[code] ?? "Unbekannter Fehler. Bitte später erneut versuchen.";
}

export class ApiFehler extends Error {
  constructor(
    readonly code: string,
    readonly status: number,
    readonly detail?: string,
  ) {
    super(fehlertext(code));
    this.name = "ApiFehler";
  }
}

export interface NeuesGeraet {
  schluessel: Hybrid;
  /** Opaque device credential for the directory: the account-signed inbox-key certificate. */
  credential: Uint8Array;
  /** SHA-256 of the device inbox token. */
  postfach: Uint8Array;
}

/** A contact's device from the key directory. */
export interface FremdesGeraet {
  /** Account-signed inbox-key certificate (`Postfachausweis`). */
  ausweis: Uint8Array;
  /** Device inbox address (SHA-256 of its token). */
  postfach: Uint8Array;
  schluesselpaket: Uint8Array;
}

/** A device of the own account (`GET /api/geraete`). */
export interface EigenesGeraet {
  /** Server device id. */
  id: number;
  /** Account-signed inbox-key certificate (carries the MLS device id). */
  ausweis: Uint8Array;
  /** Day added (days since the Unix epoch). */
  tag: number;
  /** The calling device. */
  dieses: boolean;
}

export interface Schluesselstatus {
  schluesselpakete: number;
  reserve: boolean;
  wenige_schluesselpakete: boolean;
}

export interface Einladung {
  code: string;
  offen: number;
  max: number;
}

export interface ApiOptionen {
  /** Origin of the server, e.g. "https://chat.marlonmagdich.de"; "" = same origin. */
  basis?: string;
  fetch?: typeof fetch;
  WebSocket?: typeof WebSocket;
  /** Signs a login challenge (called for login and automatic re-login after 401). */
  anmeldungSignieren?: (herausforderung: Uint8Array) => Promise<Hybrid>;
  /** Device Ed25519 key for login. */
  geraetEd25519?: Uint8Array;
}

export class Api {
  sitzung: string | undefined;
  private readonly basis: string;
  private readonly f: typeof fetch;

  constructor(private o: ApiOptionen = {}) {
    this.basis = (o.basis ?? "").replace(/\/$/, "");
    this.f = o.fetch ?? ((...a) => fetch(...a));
  }

  /** Sets the device used for (re-)login. */
  geraetSetzen(ed25519: Uint8Array, signieren: (h: Uint8Array) => Promise<Hybrid>): void {
    this.o = { ...this.o, geraetEd25519: ed25519, anmeldungSignieren: signieren };
  }

  /** Forgets session and device (lock). */
  vergessen(): void {
    this.sitzung = undefined;
    this.o = { ...this.o, geraetEd25519: undefined, anmeldungSignieren: undefined };
  }

  private async roh(methode: string, pfad: string, body?: unknown): Promise<unknown> {
    const kopf: Record<string, string> = {};
    if (body !== undefined) kopf["content-type"] = "application/json";
    if (this.sitzung) kopf.authorization = `Bearer ${this.sitzung}`;
    let r: Response;
    try {
      r = await this.f(this.basis + pfad, {
        method: methode,
        headers: kopf,
        body: body === undefined ? undefined : JSON.stringify(body),
        credentials: "omit",
        cache: "no-store",
      });
    } catch {
      throw new ApiFehler("netzwerk", 0);
    }
    const text = await r.text();
    let wert: Record<string, unknown> = {};
    try {
      wert = text ? (JSON.parse(text) as Record<string, unknown>) : {};
    } catch {
      /* non-JSON body (proxy error page) */
    }
    if (!r.ok) {
      const code = typeof wert.fehler === "string" ? wert.fehler : r.status >= 500 ? "intern" : "ungueltig";
      throw new ApiFehler(code, r.status, typeof wert.detail === "string" ? wert.detail : undefined);
    }
    return wert;
  }

  /** Binary request with a session (file blobs); returns the response body as bytes. */
  private async binaer(methode: string, pfad: string, body?: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
    const einmal = async (): Promise<Uint8Array<ArrayBuffer>> => {
      const kopf: Record<string, string> = {};
      if (body) kopf["content-type"] = "application/octet-stream";
      if (this.sitzung) kopf.authorization = `Bearer ${this.sitzung}`;
      let r: Response;
      try {
        r = await this.f(this.basis + pfad, { method: methode, headers: kopf, body, credentials: "omit", cache: "no-store" });
      } catch {
        throw new ApiFehler("netzwerk", 0);
      }
      if (!r.ok) {
        let code = r.status >= 500 ? "intern" : "ungueltig";
        try {
          const w = (await r.json()) as Record<string, unknown>;
          if (typeof w.fehler === "string") code = w.fehler;
        } catch {
          /* non-JSON body */
        }
        throw new ApiFehler(code, r.status);
      }
      try {
        return new Uint8Array(await r.arrayBuffer());
      } catch {
        throw new ApiFehler("netzwerk", 0);
      }
    };
    if (!this.sitzung) await this.anmelden();
    try {
      return await einmal();
    } catch (e) {
      if (!(e instanceof ApiFehler) || e.code !== "nicht_angemeldet") throw e;
      await this.anmelden();
      return einmal();
    }
  }

  /** Uploads an encrypted blob for `erwartet` recipient devices; returns its capability. */
  async dateiHochladen(blob: Uint8Array<ArrayBuffer>, erwartet: number): Promise<string> {
    const a = await this.binaer("POST", `/api/dateien?erwartet=${erwartet}`, blob);
    const v = JSON.parse(new TextDecoder().decode(a)) as { datei?: unknown };
    if (typeof v.datei !== "string") throw new ApiFehler("intern", 500);
    return v.datei;
  }

  /** Downloads an encrypted blob (capability + this device's random reader id). */
  dateiLaden(ref: string, leser: string): Promise<Uint8Array<ArrayBuffer>> {
    return this.binaer("GET", `/api/dateien/${encodeURIComponent(ref)}?leser=${encodeURIComponent(leser)}`);
  }

  /** Acknowledges a verified download; the server deletes the blob after all recipients. */
  async dateiQuittieren(ref: string, leser: string): Promise<void> {
    await this.mitSitzung("POST", `/api/dateien/${encodeURIComponent(ref)}/quittung`, { leser });
  }

  /** Request with a session; on an expired session logs in once more and retries. */
  private async mitSitzung(methode: string, pfad: string, body?: unknown): Promise<unknown> {
    if (!this.sitzung) await this.anmelden();
    try {
      return await this.roh(methode, pfad, body);
    } catch (e) {
      if (!(e instanceof ApiFehler) || e.code !== "nicht_angemeldet") throw e;
      await this.anmelden();
      return this.roh(methode, pfad, body);
    }
  }

  async herausforderung(): Promise<Uint8Array> {
    const v = (await this.roh("POST", "/api/herausforderung")) as { herausforderung: string };
    return ausB64(v.herausforderung);
  }

  /** In invite mode needs a valid invite (the server does not reveal names without one). */
  async nameFrei(name: string, einladung: string): Promise<boolean> {
    const v = (await this.roh("POST", "/api/name", { name, einladung: einladung || null })) as {
      frei: boolean;
    };
    return v.frei;
  }

  /** Registers; `signieren` gets the challenge and returns the proof. Sets the session. */
  async registrieren(
    name: string,
    einladung: string,
    geraet: NeuesGeraet,
    signieren: (herausforderung: Uint8Array) => Promise<Hybrid>,
  ): Promise<void> {
    const h = await this.herausforderung();
    const sig = await signieren(h);
    const v = (await this.roh("POST", "/api/konto", {
      name,
      einladung: einladung || null,
      herausforderung: b64(h),
      geraet: {
        ed25519: b64(geraet.schluessel.ed25519),
        mldsa: b64(geraet.schluessel.mldsa),
        credential: b64(geraet.credential),
        postfach: b64(geraet.postfach),
        signatur_ed25519: b64(sig.ed25519),
        signatur_mldsa: b64(sig.mldsa),
      },
    })) as { sitzung: string };
    this.sitzung = v.sitzung;
  }

  /** Challenge login with the device keys. */
  async anmelden(): Promise<void> {
    const { geraetEd25519, anmeldungSignieren } = this.o;
    if (!geraetEd25519 || !anmeldungSignieren) throw new ApiFehler("nicht_angemeldet", 401);
    const h = await this.herausforderung();
    const sig = await anmeldungSignieren(h);
    const v = (await this.roh("POST", "/api/anmeldung", {
      ed25519: b64(geraetEd25519),
      herausforderung: b64(h),
      signatur_ed25519: b64(sig.ed25519),
      signatur_mldsa: b64(sig.mldsa),
    })) as { sitzung: string };
    this.sitzung = v.sitzung;
  }

  async abmelden(): Promise<void> {
    if (this.sitzung) await this.roh("POST", "/api/abmeldung").catch(() => undefined);
    this.sitzung = undefined;
  }

  async kontoLoeschen(): Promise<void> {
    await this.mitSitzung("DELETE", "/api/konto");
    this.sitzung = undefined;
  }

  async einladungErstellen(): Promise<Einladung> {
    return (await this.mitSitzung("POST", "/api/einladungen")) as Einladung;
  }

  async einladungen(): Promise<{ offen: number; max: number }> {
    return (await this.mitSitzung("GET", "/api/einladungen")) as { offen: number; max: number };
  }

  async schluesselStatus(): Promise<Schluesselstatus> {
    return (await this.mitSitzung("GET", "/api/schluesselpakete")) as Schluesselstatus;
  }

  async schluesselHochladen(pakete: Uint8Array[], reserve?: Uint8Array): Promise<Schluesselstatus> {
    return (await this.mitSitzung("POST", "/api/schluesselpakete", {
      pakete: pakete.map(b64),
      reserve: reserve ? b64(reserve) : undefined,
    })) as Schluesselstatus;
  }

  /**
   * Devices of account `name` (exact username; there is no listing or search) with one key
   * package each. Own call excludes this device. `nicht_gefunden` if none.
   */
  async geraeteAbrufen(name: string): Promise<FremdesGeraet[]> {
    const v = (await this.mitSitzung("GET", `/api/schluesselpakete/${encodeURIComponent(name)}`)) as {
      geraete: { credential: string; postfach: string; schluesselpaket: string }[];
    };
    return v.geraete.map((g) => ({
      ausweis: ausB64(g.credential),
      postfach: ausB64(g.postfach),
      schluesselpaket: ausB64(g.schluesselpaket),
    }));
  }

  // ---- devices (BA-09) ----

  /** One-time ticket that lets one new device join this account (10 min). */
  async geraeteTicket(): Promise<Uint8Array> {
    const v = (await this.mitSitzung("POST", "/api/geraete/ticket")) as { ticket: string };
    return ausB64(v.ticket);
  }

  /** New linked device: registers with the ticket from the linking package; opens a session. */
  async geraetHinzufuegen(
    ticket: Uint8Array,
    geraet: NeuesGeraet,
    signieren: (herausforderung: Uint8Array) => Promise<Hybrid>,
  ): Promise<string> {
    const h = await this.herausforderung();
    const sig = await signieren(h);
    const v = (await this.roh("POST", "/api/geraete", {
      ticket: b64(ticket),
      herausforderung: b64(h),
      geraet: {
        ed25519: b64(geraet.schluessel.ed25519),
        mldsa: b64(geraet.schluessel.mldsa),
        credential: b64(geraet.credential),
        postfach: b64(geraet.postfach),
        signatur_ed25519: b64(sig.ed25519),
        signatur_mldsa: b64(sig.mldsa),
      },
    })) as { sitzung: string; name: string };
    this.sitzung = v.sitzung;
    return v.name;
  }

  /** Devices of the own account. */
  async geraeteListe(): Promise<EigenesGeraet[]> {
    const v = (await this.mitSitzung("GET", "/api/geraete")) as {
      geraete: { id: number; ausweis: string; tag: number; dieses: boolean }[];
    };
    return v.geraete.map((g) => ({ ...g, ausweis: ausB64(g.ausweis) }));
  }

  /** Removes another device of the own account (sessions, key packages, inbox). */
  async geraetEntfernen(id: number): Promise<void> {
    await this.mitSitzung("DELETE", `/api/geraete/${id}`);
  }

  /** Push (BA-09): the server's VAPID key (null = push off on the server). */
  async pushInfo(): Promise<{ vapid: string | null }> {
    const v = (await this.roh("GET", "/api/push")) as { vapid?: unknown };
    return { vapid: typeof v.vapid === "string" ? v.vapid : null };
  }

  /** Stores this device's push subscription (one per device). */
  async pushSetzen(abo: PushAbo): Promise<void> {
    await this.mitSitzung("PUT", "/api/push", abo);
  }

  /** Push off for this device. */
  async pushLoeschen(): Promise<void> {
    await this.mitSitzung("DELETE", "/api/push");
  }

  /** Existing device: stores the sealed linking package on the QR code's channel. */
  async kopplungAblegen(kanal: Uint8Array, paket: Uint8Array<ArrayBuffer>): Promise<void> {
    await this.binaer("PUT", `/api/kopplung/${b64(kanal)}`, paket);
  }

  /** New device (no session): the linking package, or undefined while none is there. */
  async kopplungAbholen(kanal: Uint8Array): Promise<Uint8Array | undefined> {
    let r: Response;
    try {
      r = await this.f(`${this.basis}/api/kopplung/${b64(kanal)}`, { credentials: "omit", cache: "no-store" });
    } catch {
      throw new ApiFehler("netzwerk", 0);
    }
    if (r.status === 204 || r.status === 404) return undefined;
    if (!r.ok) throw new ApiFehler(r.status === 429 ? "zu_viele_anfragen" : r.status >= 500 ? "intern" : "ungueltig", r.status);
    return new Uint8Array(await r.arrayBuffer());
  }

  /** New contact invite code (24 h, single use). */
  async kontaktcodeErstellen(): Promise<string> {
    return ((await this.mitSitzung("POST", "/api/kontaktcodes")) as { code: string }).code;
  }

  /** Redeems a contact invite code; returns the inviter's username. */
  async kontaktcodeEinloesen(code: string): Promise<string> {
    return ((await this.mitSitzung("POST", "/api/kontaktcodes/einloesen", { code })) as { name: string }).name;
  }

  /** Opens the relay WebSocket (logs in first if needed). */
  async verbinden(beiNachricht: (v: Record<string, unknown>) => void): Promise<Verbindung> {
    if (!this.sitzung) await this.anmelden();
    const v = new Verbindung(this, beiNachricht, this.o.WebSocket ?? WebSocket);
    v.starten();
    return v;
  }

  wsUrl(): string {
    const basis = this.basis || (typeof location !== "undefined" ? location.origin : "");
    return basis.replace(/^http/, "ws") + "/api/ws";
  }
}

/** Reconnect delays: 1 s doubling up to 60 s, with ±20 % jitter. */
export function wartezeit(versuch: number, zufall = Math.random()): number {
  const basis = Math.min(60_000, 1000 * 2 ** Math.min(versuch, 6));
  return Math.round(basis * (0.8 + 0.4 * zufall));
}

/** Relay connection with automatic reconnect and backoff. */
export class Verbindung {
  private ws: WebSocket | undefined;
  private versuch = 0;
  private zu = false;
  private naechste = 1;
  private offen = new Map<number, { ok: (v: Record<string, unknown>) => void; nein: (e: Error) => void }>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private wartende: (() => void)[] = [];
  verbunden = false;

  constructor(
    private readonly api: Api,
    private readonly beiNachricht: (v: Record<string, unknown>) => void,
    private readonly Ws: typeof WebSocket,
  ) {}

  starten(): void {
    if (this.zu) return;
    const ws = new this.Ws(this.api.wsUrl());
    this.ws = ws;
    ws.onopen = () => {
      ws.send(JSON.stringify({ id: 0, typ: "anmelden", sitzung: this.api.sitzung }));
    };
    ws.onmessage = (e: MessageEvent) => {
      let v: Record<string, unknown>;
      try {
        v = JSON.parse(String(e.data)) as Record<string, unknown>;
      } catch {
        return;
      }
      if (v.id === 0) {
        if (v.ok) {
          this.verbunden = true;
          this.versuch = 0;
          for (const w of this.wartende.splice(0)) w();
          this.beiNachricht({ typ: "verbunden" });
        } else if (v.fehler === "nicht_angemeldet") {
          // Session expired: log in again, then reconnect.
          ws.close();
          void this.api.anmelden().catch(() => undefined);
        }
        return;
      }
      const o = typeof v.id === "number" ? this.offen.get(v.id) : undefined;
      if (o) {
        this.offen.delete(v.id as number);
        if (v.ok) o.ok(v);
        else o.nein(new ApiFehler(String(v.fehler ?? "intern"), 0));
      } else {
        this.beiNachricht(v);
      }
    };
    ws.onclose = () => {
      this.verbunden = false;
      for (const o of this.offen.values()) o.nein(new ApiFehler("netzwerk", 0));
      this.offen.clear();
      if (this.zu) return;
      this.timer = setTimeout(() => this.starten(), wartezeit(this.versuch++));
    };
  }

  /** Resolves once the connection is logged in (rejects with `netzwerk` after `ms`). */
  bereit(ms = 10_000): Promise<void> {
    if (this.verbunden) return Promise.resolve();
    return new Promise((ok, nein) => {
      const t = setTimeout(() => {
        this.wartende = this.wartende.filter((w) => w !== fertig);
        nein(new ApiFehler("netzwerk", 0));
      }, ms);
      const fertig = () => {
        clearTimeout(t);
        ok();
      };
      this.wartende.push(fertig);
    });
  }

  /** Sends a request and resolves with the server's reply. */
  anfrage(typ: string, felder: Record<string, unknown> = {}): Promise<Record<string, unknown>> {
    const ws = this.ws;
    if (!ws || !this.verbunden) return Promise.reject(new ApiFehler("netzwerk", 0));
    const id = this.naechste++;
    return new Promise((ok, nein) => {
      this.offen.set(id, { ok, nein });
      ws.send(JSON.stringify({ ...felder, id, typ }));
    });
  }

  schliessen(): void {
    this.zu = true;
    clearTimeout(this.timer);
    this.ws?.close();
  }
}

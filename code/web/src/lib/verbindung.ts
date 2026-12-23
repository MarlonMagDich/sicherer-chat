// Relay WebSocket of the chat server with reconnect and backoff – split out of api.ts (T-18).
import type { Api } from "./api";
import { ApiFehler } from "./apifehler";

/** Reconnect delays: 1 s doubling up to 60 s, with ±20 % jitter. */
export function wartezeit(versuch: number, zufall = Math.random()): number {
  const basis = Math.min(60_000, 1000 * 2 ** Math.min(versuch, 6));
  return Math.round(basis * (0.8 + 0.4 * zufall));
}

/** Without a reply for this long the socket counts as dead (tab slept, network changed). */
export const ANTWORT_MS = 30_000;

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
    private readonly api: Pick<Api, "wsUrl" | "sitzung" | "anmelden">,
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
      if (this.ws !== ws) return; // given up before (see `aufgeben`)
      this.ws = undefined;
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
      const frist = setTimeout(() => this.aufgeben(ws), ANTWORT_MS);
      const mit =
        <T>(f: (x: T) => void) =>
        (x: T) => {
          clearTimeout(frist);
          f(x);
        };
      this.offen.set(id, { ok: mit(ok), nein: mit(nein) });
      ws.send(JSON.stringify({ ...felder, id, typ }));
    });
  }

  /** Drops a dead socket at once (its own `close` event can take minutes) and reconnects. */
  private aufgeben(ws: WebSocket): void {
    if (this.ws !== ws) return;
    ws.onclose?.(new Event("close") as CloseEvent);
    ws.close();
  }

  schliessen(): void {
    this.zu = true;
    clearTimeout(this.timer);
    this.ws?.close();
  }
}

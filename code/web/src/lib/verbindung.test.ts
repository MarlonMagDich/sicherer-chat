// Relay socket: a dead connection (tab slept) is given up after the reply timeout.
import { afterEach, describe, expect, it, vi } from "vitest";
import { ANTWORT_MS, Verbindung } from "./verbindung";

class Socket {
  static alle: Socket[] = [];
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: unknown) => void;
  gesendet: string[] = [];
  close = vi.fn();
  constructor() {
    Socket.alle.push(this);
  }
  send(d: string) {
    this.gesendet.push(d);
  }
  antwort(v: unknown) {
    this.onmessage?.({ data: JSON.stringify(v) });
  }
}

const api = { wsUrl: () => "ws://test", sitzung: "s", anmelden: () => Promise.resolve() };

describe("Verbindung", () => {
  afterEach(() => {
    vi.useRealTimers();
    Socket.alle = [];
  });

  it("gibt einen toten Socket auf und verbindet neu, ein beantworteter bleibt", async () => {
    vi.useFakeTimers();
    const v = new Verbindung(api as never, () => undefined, Socket as never);
    v.starten();
    const s = Socket.alle[0]!;
    s.antwort({ id: 0, ok: true });
    const gut = v.anfrage("abholen");
    s.antwort({ id: 1, ok: true });
    await gut;
    await vi.advanceTimersByTimeAsync(ANTWORT_MS + 1);
    expect(v.verbunden).toBe(true);

    const tot = expect(v.anfrage("abholen")).rejects.toMatchObject({ code: "netzwerk" });
    await vi.advanceTimersByTimeAsync(ANTWORT_MS + 1);
    await tot;
    expect(v.verbunden).toBe(false);
    expect(s.close).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(2_000);
    expect(Socket.alle).toHaveLength(2);
    // The late close event of the old socket changes nothing.
    Socket.alle[1]!.antwort({ id: 0, ok: true });
    s.onclose?.({});
    expect(v.verbunden).toBe(true);
    v.schliessen();
  });
});

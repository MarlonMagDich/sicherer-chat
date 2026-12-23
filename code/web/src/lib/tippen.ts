// Typing indicator (R-35, D-40, AE-23), memory only; same rules as `crates/klient/src/tippen.rs`.
// Incoming `tippt` marks a member as typing for 6 s. Own signals: at most one per 3.2 s and chat
// (the server allows one per 3 s), the start is repeated every 4 s while typing goes on, and
// without input for 10 s typing counts as stopped.

export const ABLAUF_MS = 6_000;
export const ABSTAND_MS = 3_200;
export const AUFFRISCHEN_MS = 4_000;
export const LEERLAUF_MS = 10_000;

/** A member typing now: account identity and name. */
export interface Tippender {
  wer: string;
  name: string;
}

interface Eigen {
  tippt: boolean;
  /** Last input change (ms). */
  eingabe: number;
  gesendet?: { zeit: number; tippt: boolean };
}

/** When the next own signal is due; undefined = the other side is up to date. */
function faelligAb(e: Eigen): number | undefined {
  if (!e.gesendet) return e.tippt ? 0 : undefined;
  if (e.gesendet.tippt !== e.tippt) return e.gesendet.zeit + ABSTAND_MS;
  return e.tippt ? e.gesendet.zeit + AUFFRISCHEN_MS : undefined;
}

export class Tippzustand {
  private empfangen = new Map<string, Map<string, { name: string; bis: number }>>();
  private eigene = new Map<string, Eigen>();

  /** A received start or stop; true if there was something to change. */
  anwenden(chat: string, wer: string, name: string, tippt: boolean, jetzt: number): boolean {
    const m = this.empfangen.get(chat) ?? new Map<string, { name: string; bis: number }>();
    if (!tippt) return m.delete(wer);
    m.set(wer, { name, bis: jetzt + ABLAUF_MS });
    this.empfangen.set(chat, m);
    return true;
  }

  /** Members typing in `chat` now, by name. */
  tippende(chat: string, jetzt: number): Tippender[] {
    return [...(this.empfangen.get(chat) ?? [])]
      .filter(([, x]) => x.bis > jetzt)
      .map(([wer, x]) => ({ wer, name: x.name }))
      .sort((a, b) => a.name.localeCompare(b.name, "de"));
  }

  /** Records what the user does now (every input change). */
  eingabe(chat: string, tippt: boolean, jetzt: number): void {
    const e = this.eigene.get(chat);
    if (e) Object.assign(e, { tippt, eingabe: jetzt });
    else if (tippt) this.eigene.set(chat, { tippt, eingabe: jetzt });
  }

  /** The own signal that goes out now, if any; records it as sent. */
  sendenFaellig(chat: string, jetzt: number): boolean | undefined {
    const e = this.eigene.get(chat);
    if (!e) return undefined;
    if (e.tippt && jetzt - e.eingabe >= LEERLAUF_MS) e.tippt = false;
    const ab = faelligAb(e);
    if (ab === undefined || ab > jetzt) return undefined;
    e.gesendet = { zeit: jetzt, tippt: e.tippt };
    return e.tippt;
  }

  /** Milliseconds until `sendenFaellig` has to be asked again; undefined = nothing open. */
  warten(chat: string, jetzt: number): number | undefined {
    const e = this.eigene.get(chat);
    let ab = e && faelligAb(e);
    if (!e || ab === undefined) return undefined;
    if (e.tippt) ab = Math.min(ab, e.eingabe + LEERLAUF_MS);
    // Bounded, so a clock set back cannot stall the timer.
    return Math.min(Math.max(ab - jetzt, 0), AUFFRISCHEN_MS);
  }

  /** Forgets a chat (switched off) or everything (lock). */
  leeren(chat?: string): void {
    if (chat === undefined) {
      this.empfangen.clear();
      this.eigene.clear();
    } else {
      this.empfangen.delete(chat);
      this.eigene.delete(chat);
    }
  }
}

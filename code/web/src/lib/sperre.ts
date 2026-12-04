// Auto-lock after inactivity. Compares wall-clock time against the last interaction on a
// short interval and on becoming visible again, so throttled background timers cannot delay
// the lock.

const EREIGNISSE = ["pointerdown", "keydown", "wheel", "touchstart"] as const;

export interface Uhr {
  jetzt(): number;
  intervall(f: () => void, ms: number): () => void;
}

const echteUhr: Uhr = {
  jetzt: () => Date.now(),
  intervall: (f, ms) => {
    const t = setInterval(f, ms);
    return () => clearInterval(t);
  },
};

export class Inaktivitaet {
  private letzte = 0;
  private halt: (() => void) | undefined;
  private readonly aktiv = () => {
    this.letzte = this.uhr.jetzt();
  };
  private readonly pruefen = () => {
    if (this.minuten > 0 && this.uhr.jetzt() - this.letzte >= this.minuten * 60_000) {
      this.stoppen();
      this.sperren();
    }
  };

  constructor(
    private minuten: number,
    private readonly sperren: () => void,
    private readonly ziel: EventTarget = globalThis,
    private readonly uhr: Uhr = echteUhr,
  ) {}

  starten(): void {
    this.stoppen();
    this.letzte = this.uhr.jetzt();
    for (const e of EREIGNISSE) this.ziel.addEventListener(e, this.aktiv, { passive: true });
    this.ziel.addEventListener("visibilitychange", this.pruefen);
    this.halt = this.uhr.intervall(this.pruefen, 15_000);
  }

  stoppen(): void {
    for (const e of EREIGNISSE) this.ziel.removeEventListener(e, this.aktiv);
    this.ziel.removeEventListener("visibilitychange", this.pruefen);
    this.halt?.();
    this.halt = undefined;
  }

  /** New timeout in minutes (0 = never). */
  setzen(minuten: number): void {
    this.minuten = minuten;
  }

  /** Tests: runs the check now. */
  jetztPruefen(): void {
    this.pruefen();
  }
}

// Self-destruct (R-08, D-02): a received message deletes itself 1 day after it was viewed, or
// 4 days after it arrived if it is never viewed. The sender's own copy counts as viewed at send.
// Default in the settings, per-chat override (control message, T07). Every device sweeps on
// start and every minute; deleted messages are dropped from the encrypted chat record.

export interface Regel {
  /** Lifetime after viewing, ms. */
  nachAnsehen: number;
  /** Lifetime if never viewed (from arrival), ms. */
  ungesehen: number;
}

const STUNDE = 3600_000;
export const STANDARD_REGEL: Regel = { nachAnsehen: 24 * STUNDE, ungesehen: 96 * STUNDE };
/** Allowed range for both values (1 hour … 30 days). */
export const MIN_MS = STUNDE;
export const MAX_MS = 30 * 24 * STUNDE;
export const FEGEN_MS = 60_000;

export interface Lebenszeit {
  empfangen: number;
  angesehen?: number;
}

export function regelGueltig(r: Regel): boolean {
  return [r.nachAnsehen, r.ungesehen].every((v) => Number.isInteger(v) && v >= MIN_MS && v <= MAX_MS);
}

/** Time (ms) at which the message deletes itself. */
export function loeschzeit(n: Lebenszeit, r: Regel): number {
  return n.angesehen !== undefined ? n.angesehen + r.nachAnsehen : n.empfangen + r.ungesehen;
}

export function abgelaufen(n: Lebenszeit, r: Regel, jetzt: number): boolean {
  return jetzt >= loeschzeit(n, r);
}

/** „löscht sich in 3 Std.“ – remaining time, coarse, German. */
export function restText(ms: number): string {
  if (ms <= 60_000) return "löscht sich gleich";
  const min = Math.ceil(ms / 60_000);
  if (min < 60) return `löscht sich in ${min} Min.`;
  const std = Math.ceil(ms / STUNDE);
  if (std < 48) return `löscht sich in ${std} Std.`;
  return `löscht sich in ${Math.ceil(ms / (24 * STUNDE))} Tagen`;
}

/** Human-readable rule for the chat header, e.g. „1 Tag nach dem Lesen · 4 Tage ungelesen“. */
export function regelText(r: Regel): string {
  // No-break space before „·“, so a wrapped line never starts with the separator.
  return `${dauerText(r.nachAnsehen)} nach dem Lesen\u00a0· ${dauerText(r.ungesehen)} ungelesen`;
}

export function dauerText(ms: number): string {
  const std = Math.round(ms / STUNDE);
  if (std % 24 === 0) {
    const t = std / 24;
    return t === 1 ? "1 Tag" : `${t} Tage`;
  }
  return std === 1 ? "1 Stunde" : `${std} Stunden`;
}

/** Choices in the settings and the chat form. */
export const NACH_ANSEHEN_WAHL = [1, 6, 24, 72, 168].map((h) => h * STUNDE);
export const UNGESEHEN_WAHL = [24, 48, 96, 168, 336, 720].map((h) => h * STUNDE);

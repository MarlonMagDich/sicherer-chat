// Epoch maintenance (R-05, protocol „Update policy“): each device sends an MLS Update commit
// after 7 days or 100 own messages, whichever comes first. Forward secrecy comes from the epoch
// change, post-compromise recovery from the fresh leaf key.
//
// Ordering (`ordnung.rs` on the server): the commit is deposited for its epoch together with the
// delivery token of the next epoch (`neuer_token`, from the staged commit). Only after the
// server's ack is it merged (`bestaetigt`); `epoche_veraltet` = lost race → `verworfen`, the
// winner is processed on the next fetch and the Update is tried again later. If the answer is
// lost, the commit stays pending (`OffenerCommit`): seeing its exact bytes in the mailbox later
// means it won; otherwise it is deposited again.

/** Update after this long since the own last Update (ms). */
export const UPDATE_NACH_MS = 7 * 24 * 3600_000;
/** … or after this many own messages. */
export const UPDATE_NACH_NACHRICHTEN = 100;

export interface Updatezaehler {
  /** Time of the own last Update (or chat start), ms. */
  zeit: number;
  /** Own messages sent since. */
  nachrichten: number;
}

/** Own commit deposited without a known outcome. */
export interface OffenerCommit {
  daten: string;
  epoche: number;
  neuerToken: string;
  /** Welcome envelopes for added devices; sent only after the ack (BA-08). */
  umschlaege?: { postfach: string; daten: string }[];
}

export function updateFaellig(z: Updatezaehler, jetzt: number): boolean {
  return jetzt - z.zeit >= UPDATE_NACH_MS || z.nachrichten >= UPDATE_NACH_NACHRICHTEN;
}

/** Counter after an own Update. */
export function updateErfolgt(jetzt: number): Updatezaehler {
  return { zeit: jetzt, nachrichten: 0 };
}

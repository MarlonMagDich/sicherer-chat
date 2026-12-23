// Test harness (BA-07): local server binary + simulated clients with their own wasm core, real
// HTTP + WebSocket and fake IndexedDB. Needs `target/debug/server` (`cargo build -p server`).
// Only imported by `*.server.test.ts`.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { IDBFactory } from "fake-indexeddb";
import { befehleErstellen, type Befehl, type Befehle } from "../kern/befehle";
import { initSync } from "../kern/pkg/kern.js";
import { webPlattform } from "../plattform";
import { Api } from "./api";
import { Konto, type KernZugriff } from "./konto";
import { Tresor } from "./speicher";

const BINAER = new URL("../../../target/debug/server", import.meta.url).pathname;
const KLEIN = { speicherKib: 19 * 1024, durchlaeufe: 2 };

export type Client = Konto & { kb: Befehle };

export interface Testserver {
  basis: string;
  client(name: string, uhr?: () => number): Promise<Client>;
  /** A device without an account yet (for linking, BA-09). */
  geraet(uhr?: () => number): Promise<Client>;
  beenden(): void;
}

function kernFuer(): KernZugriff & { b: Befehle } {
  const b = befehleErstellen();
  return {
    b,
    rufen: (<B extends Befehl>(n: B, ...args: Parameters<Befehle[B]>) =>
      Promise.resolve().then(() => (b[n] as (...a: unknown[]) => unknown)(...args))) as KernZugriff["rufen"],
    beenden: () => b.schliessen(),
  };
}

/** Starts the server on a random port (at most 10 registrations per test file). */
export async function serverStarten(): Promise<Testserver> {
  if (!existsSync(BINAER)) throw new Error(`Server-Binary fehlt: ${BINAER} (cargo build -p server)`);
  initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
  const verzeichnis = mkdtempSync(join(tmpdir(), "chat-test-"));
  const port = 20000 + Math.floor(Math.random() * 20000);
  const basis = `http://127.0.0.1:${port}`;
  const prozess: ChildProcess = spawn(BINAER, [], {
    env: {
      ...process.env,
      CHAT_ADRESSE: `127.0.0.1:${port}`,
      CHAT_DATEN: verzeichnis,
      CHAT_WEB: verzeichnis,
      CHAT_REGISTRIERUNG: "offen",
      // Simulated clients have no App Attest / Play Integrity (BA-21).
      CHAT_ATTESTIERUNG: "aus",
    },
    stdio: "ignore",
  });
  const offen: Konto[] = [];
  const s: Testserver = {
    basis,
    async client(name, uhr) {
      const c = await s.geraet(uhr);
      await c.registrieren(name, "", "eine lange Passphrase");
      return c;
    },
    async geraet(uhr) {
      const p = webPlattform(new IDBFactory());
      const k = kernFuer();
      const tresor = new Tresor(p, (a, sz, m, t) => Promise.resolve(k.b.argon2id(a, sz, m, t)), KLEIN);
      const konto = new Konto(p, tresor, new Api({ basis, WebSocket }), k, uhr);
      offen.push(konto);
      return Object.assign(konto, { kb: k.b });
    },
    beenden() {
      for (const k of offen) k.sperren();
      prozess.kill();
      rmSync(verzeichnis, { recursive: true, force: true });
    },
  };
  // Up to 30 s: with all server suites starting in parallel, 10 s was not always enough.
  for (let i = 0; i < 300; i++) {
    const ok = await fetch(`${basis}/api/gesundheit`).then(
      (r) => r.ok,
      () => false,
    );
    if (ok) return s;
    await new Promise((r) => setTimeout(r, 100));
  }
  s.beenden();
  throw new Error("Server startet nicht");
}

/** Contact via invite code; both sides joined. */
export async function verbinden(a: Client, b: Client): Promise<string> {
  const code = await a.beziehungen.codeErstellen();
  const k = await b.beziehungen.codeEinloesen(code);
  await a.eingangAbholen();
  return k.gruppe;
}

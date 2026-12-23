/// <reference lib="webworker" />
// Service worker (BA-10, R-14): serves only the pinned, signature-checked version from the
// cache (logic in sw/versionen.ts); updates are staged after verification and activated only
// when the page asks (user confirmed). Built separately as a classic script (vite.sw.config.ts).
// Not registered in native builds (apps rely on store signing, lib/aktualisierung.ts).
import init, { releasePruefen } from "./kern/pkg/kern.js";
import wasmUrl from "./kern/pkg/kern_bg.wasm?url";
import { RELEASE_SCHLUESSEL } from "./release-schluessel";
import { Versionen } from "./sw/versionen";

declare const self: ServiceWorkerGlobalScope;

const schluessel = Uint8Array.from(atob(RELEASE_SCHLUESSEL), (z) => z.charCodeAt(0));
let kernBereit: Promise<unknown> | undefined;

/** Crypto core for the signature check; the wasm comes from the pinned cache when present. */
function kernLaden(): Promise<unknown> {
  kernBereit ??= (async () => {
    const gepinnt = await caches.match(wasmUrl);
    const roh = await (gepinnt ?? (await fetch(wasmUrl))).arrayBuffer();
    return init({ module_or_path: roh });
  })().catch((e: unknown) => {
    kernBereit = undefined;
    throw e;
  });
  return kernBereit;
}

const versionen = new Versionen({
  herkunft: self.location.origin,
  caches: self.caches,
  fetch: (e, o) => fetch(e, o),
  signaturPruefen: async (manifest, signatur) => {
    await kernLaden();
    return releasePruefen(schluessel, manifest, signatur);
  },
});

async function sha256Hex(daten: Uint8Array<ArrayBuffer>): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest("SHA-256", daten));
  return Array.from(h, (b) => b.toString(16).padStart(2, "0")).join("");
}

type Auftrag ={ art: "pruefen" | "aktivieren" | "status" };

self.addEventListener("install", (ereignis) => {
  // First install pins the server's signed version (trust on first use); a failed check leaves
  // the app unpinned (network), the page shows the warning and retries the pin on its checks
  // (PC-06). A replaced sw.js keeps the pin.
  ereignis.waitUntil(
    (async () => {
      if (!(await versionen.aktiv())) await versionen.pruefen().catch(() => undefined);
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener("activate", (ereignis) => {
  ereignis.waitUntil(self.clients.claim());
});

self.addEventListener("fetch", (ereignis) => {
  const url = new URL(ereignis.request.url);
  if (ereignis.request.method !== "GET" || url.origin !== self.location.origin) return;
  if (url.pathname.startsWith("/api/")) return;
  ereignis.respondWith(
    versionen.antwort(ereignis.request).then((a) => a ?? fetch(ereignis.request)),
  );
});

self.addEventListener("message", (ereignis) => {
  const port = ereignis.ports[0];
  const auftrag = ereignis.data as Auftrag;
  if (!port) return;
  const arbeit = (async () => {
    if (auftrag.art === "pruefen") return versionen.pruefen();
    if (auftrag.art === "aktivieren") return { aktiviert: await versionen.aktivieren() };
    const z = await versionen.zustand();
    const aktiv = await versionen.aktiv();
    const hash = z.aktiv ? await sha256Hex(new TextEncoder().encode(z.aktiv.manifest)) : undefined;
    return { aktiv: aktiv?.version, notizen: aktiv?.notizen, bereit: z.bereit?.version, manifest: hash };
  })().catch((e: unknown) => ({ stand: "fehler", meldung: String(e) }));
  ereignis.waitUntil(arbeit.then((a) => port.postMessage(a)));
});

// Push (BA-09, D-22): the push carries no payload; whatever arrives, only the generic text is
// shown. One notification replaces the previous one (same tag).
self.addEventListener("push", (ereignis) => {
  ereignis.waitUntil(
    self.registration.showNotification("Sicherer Chat", {
      body: "Neue Nachricht",
      tag: "neue-nachricht",
      icon: "/icons/icon-192_1.png",
    }),
  );
});

self.addEventListener("notificationclick", (ereignis) => {
  ereignis.notification.close();
  ereignis.waitUntil(
    (async () => {
      const fenster = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      const offen = fenster.find((f) => new URL(f.url).origin === self.location.origin);
      if (!offen) {
        await self.clients.openWindow("/");
        return;
      }
      // The page reloads its open chat (AE-23). The push has no payload (D-22), so `chat` is
      // only known if a notification ever carries it; `null` = whatever chat is open. Posted
      // first: `focus()` may be refused.
      const chat = (ereignis.notification.data as { chat?: string } | null)?.chat ?? null;
      offen.postMessage({ art: "neu_laden", chat });
      await offen.focus();
    })(),
  );
});

export {};

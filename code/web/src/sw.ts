/// <reference lib="webworker" />
// Placeholder service worker (BA-02 T09). Version pinning and signed updates follow in BA-10;
// until then no fetch handler and no cache, so the browser always loads the current build.
declare const self: ServiceWorkerGlobalScope;

self.addEventListener("install", () => {
  void self.skipWaiting();
});

self.addEventListener("activate", (ereignis) => {
  ereignis.waitUntil(self.clients.claim());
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
      if (offen) await offen.focus();
      else await self.clients.openWindow("/");
    })(),
  );
});

export {};

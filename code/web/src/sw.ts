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

export {};

// Invitation page (FE-15). The code is only in the fragment: it never reaches the server and
// this script sends nothing. Cache busting: rename to einladung_4.js on every change.
"use strict";
(() => {
  const treffer = /^#(kontakt|einladung)=([0-9A-Za-z-]{24,48})$/.exec(location.hash);
  // Links sent before FE-15 point to the start page.
  if (location.pathname === "/") {
    if (treffer) location.replace("/einladung" + location.hash);
    return;
  }
  const el = (id) => document.getElementById(id);
  const android = /Android/i.test(navigator.userAgent);
  const iphone = /iPhone|iPad|iPod/i.test(navigator.userAgent);
  if (android) el("iphone").hidden = true;
  if (iphone) el("android").hidden = el("android-hinweis").hidden = true;
  addEventListener("hashchange", () => location.reload());
  if (!treffer) return;

  const [, art, code] = treffer;
  el("ohne-code").hidden = true;
  el("code").textContent = code;
  el("code-titel").textContent = art === "kontakt" ? "Dein Kontaktcode" : "Dein Einladungscode";
  el("code-bereich").hidden = false;
  el("anleitung").textContent =
    art === "kontakt"
      ? "Öffnet sich die App nicht? Tippe in mmd. chat auf „Kontakte“, dann auf „Per Einladungscode“ und füge den Code ein. Er gilt 24 Stunden und nur einmal. Für ein neues Konto brauchst du außerdem einen Einladungscode."
      : "Öffnet sich die App nicht? Tippe in mmd. chat auf „Konto erstellen“ und füge den Code ein. Er gilt nur einmal.";
  el("anleitung").hidden = false;

  // Both ways are bound to our app, so no other app can take the code.
  // iPhone: Universal Link on a second own host, because Safari does not open the app for a link
  // to the same site. Without the app that host redirects back here with ?app=fehlt; the browser
  // keeps the fragment and never sends it. Android: intent bound to our package.
  if (iphone) {
    el("oeffnen").href = `https://chat-app.marlonmagdich.de/einladung#${art}=${code}`;
    el("oeffnen").hidden = false;
    el("app-fehlt").hidden = new URLSearchParams(location.search).get("app") !== "fehlt";
  }
  if (android) {
    el("oeffnen").href =
      `intent://einladung/${art}/${code}#Intent;scheme=mmdchat;package=de.marlonmagdich.chat;` +
      `S.browser_fallback_url=${encodeURIComponent(location.href)};end`;
    el("oeffnen").hidden = false;
  }
  el("kopieren").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code);
      el("kopiert").textContent = "Code kopiert.";
    } catch {
      el("kopiert").textContent = "Kopieren hat nicht geklappt. Markiere den Code und kopiere ihn von Hand.";
    }
  });
})();

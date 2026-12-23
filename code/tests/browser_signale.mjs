// BA-35 T08 (AE-23): chat signals of the web client in a real browser. Starts everything itself:
//   node tests/browser_signale.mjs <screenshot dir>
// Needs `target/debug/server` and `web/dist`. The server serves no web client and refuses browser
// origins since BA-17, so a small local proxy serves `dist` and forwards `/api` without `Origin`.
// It can also hold back requests, to make the loading states visible.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import net from "node:net";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";
import { passphraseUndAbfrage, vorFormular } from "./registrierung.mjs";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");

const ziel = process.argv[2];
if (!ziel) throw new Error("Screenshot-Ordner fehlt");
mkdirSync(ziel, { recursive: true });
const code = new URL("..", import.meta.url).pathname;
const dist = join(code, "web/dist");
let pass = ""; // generated at registration
const text = (t) => `::-p-text(${t})`;
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [] };

// ---- server and proxy
const daten = mkdtempSync(join(tmpdir(), "chat-ba35-"));
const sPort = 20000 + Math.floor(Math.random() * 20000);
const server = spawn(join(code, "target/debug/server"), [], {
  env: { ...process.env, CHAT_ADRESSE: `127.0.0.1:${sPort}`, CHAT_DATEN: daten, CHAT_WEB: daten, CHAT_REGISTRIERUNG: "offen", CHAT_ATTESTIERUNG: "aus" },
  stdio: "ignore",
});
const TYP = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".png": "image/png", ".webmanifest": "application/manifest+json" };
const CSP =
  "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; " +
  "worker-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const halt = { http: null, ws: null }; // promises that hold requests / relay data back
const kopf = (h) => ({ ...h, host: `127.0.0.1:${sPort}`, origin: undefined });
const proxy = http.createServer(async (q, a) => {
  const pfad = new URL(q.url, "http://x").pathname;
  if (pfad.startsWith("/api/")) {
    await halt.http;
    const headers = Object.fromEntries(Object.entries(kopf(q.headers)).filter(([, v]) => v !== undefined));
    const w = http.request({ port: sPort, host: "127.0.0.1", path: q.url, method: q.method, headers }, (r) => {
      a.writeHead(r.statusCode, r.headers);
      r.pipe(a);
    });
    w.on("error", () => a.destroy());
    return void q.pipe(w);
  }
  try {
    const datei = readFileSync(join(dist, normalize(pfad === "/" ? "/index.html" : pfad)));
    a.writeHead(200, { "content-type": TYP[extname(pfad)] ?? "text/html", "content-security-policy": CSP });
    a.end(datei);
  } catch {
    a.writeHead(404).end();
  }
});
proxy.on("upgrade", async (q, c) => {
  c.on("error", () => undefined);
  await halt.ws;
  const w = net.connect(sPort, "127.0.0.1", () => {
    const zeilen = Object.entries(kopf(q.headers)).filter(([, v]) => v !== undefined).map(([k, v]) => `${k}: ${v}`);
    w.write(`GET ${q.url} HTTP/1.1\r\n${zeilen.join("\r\n")}\r\n\r\n`);
    c.on("data", async (d) => { c.pause(); await halt.ws; w.write(d); c.resume(); });
    w.pipe(c);
  });
  w.on("error", () => c.destroy());
  c.on("close", () => w.destroy());
});
await new Promise((ok) => proxy.listen(0, "127.0.0.1", ok));
const basis = `http://localhost:${proxy.address().port}`;
for (let i = 0; i < 100 && !(await fetch(`http://127.0.0.1:${sPort}/api/gesundheit`).then((r) => r.ok, () => false)); i++) await pause(100);
/** Holds back `was` while `f` runs. */
async function aufhalten(was, f) {
  let los;
  halt[was] = new Promise((ok) => (los = ok));
  try { return await f(); } finally { halt[was] = null; los(); }
}

// ---- browser
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
async function seite(ctx, [b, h, mobil], ruhig = false) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil });
  if (ruhig) await p.emulateMediaFeatures([{ name: "prefers-reduced-motion", value: "reduce" }]);
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${r.url()}`));
  p.setDefaultTimeout(15000);
  return p;
}
async function bild(p, name) {
  const [ist, soll] = await p.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
  if (ist > soll) bericht.ueberlauf.push(`${name}: ${ist} > ${soll}`);
  await p.screenshot({ path: `${ziel}/${name}.png` });
  bericht.bilder.push(`${ziel}/${name}.png`);
}
async function registrieren(p, name) {
  await p.goto(basis);
  await vorFormular(p);
  await p.locator("#name").fill(name);
  const neu = await passphraseUndAbfrage(p);
  await p.waitForSelector("#chats-titel");
  return neu;
}
const nav = (p, wohin) => p.locator(`nav ::-p-text(${wohin})`).click();
const stil = (p, wahl, was) => p.$eval(wahl, (e, w) => getComputedStyle(e)[w], was);
const seiten = [];
async function schritt(n, f) {
  const start = Date.now();
  try {
    await f();
    bericht.schritte.push(`ok ${n} (${Date.now() - start} ms)`);
  } catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${e.message.split("\n")[0]}`);
    bericht.fehler.push(n);
    bericht.debug = await Promise.all(seiten.map((p) => p.evaluate(() => document.body.innerText.replace(/\s+/g, " ").slice(0, 500)).catch(String)));
    throw e;
  }
}

try {
  const [ca, cb] = [await browser.createBrowserContext(), await browser.createBrowserContext()];
  const a = await seite(ca, [390, 844, true]);
  const b = await seite(cb, [1280, 800, false], true);
  seiten.push(a, b);
  const cdp = await a.createCDPSession();
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: { protocol: "ctap2", ctap2Version: "ctap2_1", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, hasPrf: true, automaticPresenceSimulation: true },
  });

  await schritt("registrieren", async () => {
    pass = await registrieren(a, "anna");
    await registrieren(b, "ben");
  });
  await schritt("kontakt", async () => {
    await nav(b, "Kontakte");
    await b.locator(text("Per Einladungscode")).click();
    await b.locator("button::-p-text(Code erstellen)").click();
    const c = await (await b.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
    await nav(a, "Kontakte");
    await a.locator(text("Per Einladungscode")).click();
    await a.locator("#kontaktcode").fill(c);
    await a.locator("button::-p-text(Einlösen)").click();
    await a.waitForSelector(text("ben ist jetzt dein Kontakt."));
    for (const [p, name] of [[a, "ben"], [b, "anna"]]) {
      await nav(p, "Chats");
      await p.locator(`.eintrag ::-p-text(${name})`).click();
      await p.waitForSelector("#nachricht-feld");
    }
  });
  await schritt("optimistisch senden, pulsierend", async () => {
    await aufhalten("ws", async () => {
      for (const t of ["Hallo Ben", "Gleich die nächste"]) {
        await a.locator("#nachricht-feld").fill(t);
        await a.locator("button::-p-text(Senden)").click();
        await a.waitForSelector(`.blase.sendet ::-p-text(${t})`, { timeout: 1500 });
      }
      if ((await a.$eval("#nachricht-feld", (e) => e.value)) !== "") throw new Error("Eingabe nicht frei");
      if ((await stil(a, ".blase.sendet", "animationName")) !== "sendet-puls") throw new Error("keine Animation");
      await bild(a, "senden-390");
    });
    await a.waitForFunction(() => document.querySelectorAll(".blase.eigen").length === 2 && !document.querySelector(".blase.sendet"));
  });
  await schritt("gelesen-Haken", async () => {
    await a.waitForFunction(() => document.querySelectorAll("[data-haken=gelesen]").length === 2);
    await bild(a, "gelesen-390");
  });
  await schritt("tippt", async () => {
    await b.type("#nachricht-feld", "Ich schreibe gerade", { delay: 20 });
    await a.waitForFunction(() => document.querySelector("[data-test=tippt]").textContent === "tippt…");
    await bild(a, "tippt-390");
    await b.locator("button::-p-text(Senden)").click();
    await a.waitForSelector(".blase ::-p-text(Ich schreibe gerade)");
    await a.waitForFunction(() => document.querySelector("[data-test=tippt]").textContent === "");
  });
  await schritt("weniger Bewegung", async () => {
    await aufhalten("ws", async () => {
      await b.locator("#nachricht-feld").fill("Ruhig");
      await b.locator("button::-p-text(Senden)").click();
      await b.waitForSelector(".blase.sendet");
      const s = [await stil(b, ".blase.sendet", "animationName"), await stil(b, ".blase.sendet", "opacity")];
      if (s[0] !== "none" || s[1] !== "0.65") throw new Error(`Animation ${s}`);
      await bild(b, "ruhig-1280");
    });
    await b.waitForFunction(() => !document.querySelector(".blase.sendet"));
  });
  await schritt("Tippen auf die Benachrichtigung lädt den offenen Chat neu", async () => {
    let geholt = 0;
    await cdp.send("Network.enable");
    cdp.on("Network.webSocketFrameSent", (e) => e.response.payloadData.includes('"abholen"') && geholt++);
    await a.evaluate(() => navigator.serviceWorker.dispatchEvent(new MessageEvent("message", { data: { art: "neu_laden", chat: null } })));
    for (let i = 0; i < 50 && !geholt; i++) await pause(50);
    if (!geholt) throw new Error("nicht abgeholt");
    await a.waitForSelector("#nachricht-feld");
  });
  await schritt("Lesebestätigungen aus: beide sehen keine", async () => {
    await a.locator("button::-p-text(Lesebestätigungen: an)").click();
    await a.select("#quittungen-wahl", "aus");
    await a.waitForFunction(() => !document.querySelector("[data-haken=gelesen]"));
    await bild(a, "chat-schalter-390");
    await b.waitForFunction(() => !document.querySelector("[data-haken=gelesen]"));
    await b.locator("button::-p-text(Lesebestätigungen: an)").click();
    await b.waitForSelector(text("anna hat Lesebestätigungen ausgeschaltet"));
    await a.select("#quittungen-wahl", "standard");
    await a.waitForFunction(() => document.querySelectorAll("[data-haken=gelesen]").length === 2);
  });
  await schritt("Gruppe mit Hinweis", async () => {
    await nav(a, "Chats");
    await a.locator("button::-p-text(Neue Gruppe)").click();
    await a.locator("#gruppe-name").fill("Ausflug");
    await a.locator(".wahl ::-p-text(ben)").click();
    await a.locator("button::-p-text(Gruppe erstellen)").click();
    await a.locator("button::-p-text(Gruppeninfo)").click();
    await a.waitForSelector(text("In Gruppen gehen Lesebestätigungen und „tippt“ verschlüsselt"));
    await a.$eval("#quittungen-wahl", (e) => e.scrollIntoView({ block: "center" }));
    await bild(a, "gruppeninfo-390");
  });
  await schritt("Einstellungen und Skelett", async () => {
    await nav(a, "Einstellungen");
    await a.waitForSelector("[data-test=quittungen]");
    if (!(await a.$eval("body", (e) => e.innerText.includes("In Gruppen gehen Lesebestätigungen")))) throw new Error("Hinweis fehlt");
    await a.$eval("[data-test=quittungen]", (e) => e.scrollIntoView({ block: "center" }));
    await bild(a, "einstellungen-390");
    await aufhalten("http", async () => {
      await a.locator("button::-p-text(Geräte verwalten)").click();
      await a.waitForSelector("[data-test=skelett]");
      await bild(a, "skelett-390");
    });
    await a.waitForSelector(text("Dieses Gerät"));
    if (await a.$("[data-test=skelett]")) throw new Error("Skelett bleibt stehen");
  });
  await schritt("Passkey einrichten", async () => {
    await nav(a, "Einstellungen");
    await a.locator("button::-p-text(Passkey einrichten)").click();
    await a.locator("#passkey-pass").fill("falsch");
    await a.locator("[data-test=passkey] button[type=submit]").click();
    await a.waitForSelector(text("Die Passphrase stimmt nicht."));
    await a.locator("#passkey-pass").fill(pass);
    await a.locator("[data-test=passkey] button[type=submit]").click();
    await a.waitForSelector(text("Passkey eingerichtet."));
  });
  await schritt("Start: Passkey fragt sofort, dann „Entsperrt“ bis zur Verbindung", async () => {
    await a.bringToFront();
    await aufhalten("ws", async () => {
      await a.reload();
      await a.waitForSelector(text("Entsperrt – Verbindung wird aufgebaut…"));
      await a.waitForSelector(".eintrag ::-p-text(Ausflug)");
      await bild(a, "entsperrt-390");
    });
    await a.waitForFunction(() => !document.body.innerText.includes("Verbindung wird aufgebaut"));
  });
  await schritt("nach dem Sperren wird nicht von selbst entsperrt", async () => {
    await a.locator("button::-p-text(Sperren)").click();
    await a.waitForSelector("button::-p-text(Mit Passkey entsperren)");
    await pause(800);
    await bild(a, "gesperrt-390");
    if (!(await a.$("#ent-pass"))) throw new Error("von selbst entsperrt");
    await a.locator("button::-p-text(Mit Passkey entsperren)").click();
    await a.waitForSelector("#chats-titel");
  });
} catch (e) {
  bericht.abbruch = String(e).split("\n")[0];
} finally {
  await browser.close();
  proxy.closeAllConnections();
  proxy.close();
  server.kill();
  rmSync(daten, { recursive: true, force: true });
}
console.log(JSON.stringify(bericht, null, 1));
const rot = bericht.abbruch || bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length;
process.exit(rot ? 1 : 0);

// BA-14 T09: smoke test of the Android app (debug build) in an emulator against production.
// Usage (CI, see .github/workflows/android.yml): emulator running, app installed and started,
//   EINLADUNGEN=<2 codes> PUPPETEER=<path to puppeteer-core> CHROME=<chrome binary> \
//   node tests/app_rauchtest.mjs https://chat.marlonmagdich.de <screenshot dir>
// The app's WebView is driven over its DevTools socket (debug builds only); the second party is
// a headless Chrome on the runner using the web version. Checks: app CSP active, wasm loads,
// `api/gesundheit` reachable through CORS, registration with an invite, contact by code,
// messages both ways. Both test accounts are deleted at the end (in-app „Konto löschen“).
// Invite codes never appear in the report. Phone screenshots go to <dir>/phoneScreenshots.
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";

const [basis, ziel] = process.argv.slice(2);
const puppeteer = createRequire(import.meta.url)(process.env.PUPPETEER ?? "puppeteer-core");
const einladungen = (process.env.EINLADUNGEN ?? "").split(",").map((x) => x.trim()).filter(Boolean);
if (einladungen.length < 2) throw new Error("EINLADUNGEN: 2 invite codes needed");
const PASS = "eine lange Passphrase für den Rauchtest 42";
const text = (t) => `::-p-text(${t})`;
const kennung = `${Date.now() % 1_000_000}`;
const namen = { app: `rauchapp${kennung}`, web: `rauchweb${kennung}` };
const bericht = { schritte: [], fehler: [], konsole: [], geloescht: [], bilder: [] };
const fotos = `${ziel}/phoneScreenshots`;
mkdirSync(fotos, { recursive: true });
const adb = (...a) => execFileSync("adb", a, { encoding: "utf8" });

let nr = 0;
function foto(titel) {
  const datei = `${fotos}/${++nr}_${titel}.png`;
  execFileSync("bash", ["-c", `adb exec-out screencap -p > '${datei}'`]);
  bericht.bilder.push(datei);
}
async function schritt(n, f) {
  try {
    await f();
    bericht.schritte.push(`ok ${n}`);
  } catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${String(e.message).split("\n")[0].replace(/einladung=[^&\s"]+/g, "einladung=…")}`);
    bericht.fehler.push(n);
    throw e;
  }
}

// ---- connect to the app's WebView
async function appSeite() {
  const frist = Date.now() + 120_000;
  for (;;) {
    const sockets = adb("shell", "cat", "/proc/net/unix").match(/webview_devtools_remote_\d+/g) ?? [];
    if (sockets.length) {
      adb("forward", "tcp:9333", `localabstract:${sockets.at(-1)}`);
      try {
        const b = await puppeteer.connect({ browserURL: "http://127.0.0.1:9333", defaultViewport: null });
        const seiten = await b.pages();
        const p = seiten.find((x) => x.url().startsWith("https://localhost"));
        if (p) return { b, p };
        await b.disconnect();
      } catch {
        /* WebView not ready yet */
      }
    }
    if (Date.now() > frist) throw new Error("WebView DevTools socket not found");
    await new Promise((r) => setTimeout(r, 2000));
  }
}

async function registrieren(p, start, name, code) {
  await p.goto(`${start}/#einladung=${encodeURIComponent(code)}`);
  if (!(await p.$("#name"))) await p.locator(text("Konto erstellen")).click();
  await p.waitForSelector("#name");
  const vorgabe = await p.$eval("#einladung", (e) => e.value);
  if (vorgabe !== code) await p.locator("#einladung").fill(code);
  await p.locator("#name").fill(name);
  await p.locator("#pass").fill(PASS);
  await p.locator("#pass2").fill(PASS);
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#chats-titel", { timeout: 90_000 });
}
const nav = (p, wohin) => p.locator(`nav ::-p-text(${wohin})`).click();
async function oeffnen(p, titel) {
  await nav(p, "Chats");
  await p.locator(`.eintrag ::-p-text(${titel})`).click({ timeout: 45_000 });
  await p.waitForSelector("#nachricht-feld");
}
async function senden(p, t) {
  await p.locator("#nachricht-feld").fill(t);
  await p.locator("button::-p-text(Senden)").click();
}
async function loeschen(p, name) {
  await nav(p, "Einstellungen");
  await p.locator("button::-p-text(Konto löschen …)").click();
  await p.locator("#loeschen-name").fill(name);
  await p.locator("button::-p-text(Endgültig löschen)").click();
  await p.waitForSelector(text("Konto erstellen"), { timeout: 30_000 });
  bericht.geloescht.push(name);
}

const { b: appBrowser, p: app } = await appSeite();
app.setDefaultTimeout(30_000);
app.on("console", (m) => m.type() === "error" && bericht.konsole.push(`app: ${m.text()}`));
app.on("pageerror", (e) => bericht.konsole.push(`app: ${e}`));
const chrome = await puppeteer.launch({ executablePath: process.env.CHROME, args: ["--no-sandbox"] });
const web = await chrome.newPage();
web.setDefaultTimeout(30_000);
web.on("console", (m) => m.type() === "error" && bericht.konsole.push(`web: ${m.text()}`));
const angelegt = [];

try {
  await schritt("start-und-csp", async () => {
    await app.waitForSelector(text("Konto erstellen"), { timeout: 90_000 });
    foto("start");
    const r = await app.evaluate(async (b) => {
      const g = await (await fetch(`${b}/api/gesundheit`, { cache: "no-store" })).json();
      let fremd = "erlaubt";
      try {
        await fetch("https://example.org/", { mode: "no-cors" });
      } catch {
        fremd = "blockiert";
      }
      return { g, fremd, wasm: typeof WebAssembly.instantiate, herkunft: location.origin };
    }, basis);
    if (r.g?.ok !== true) throw new Error(`gesundheit: ${JSON.stringify(r.g)}`);
    if (r.fremd !== "blockiert") throw new Error("app CSP does not block other hosts");
    if (r.herkunft !== "https://localhost") throw new Error(`origin ${r.herkunft}`);
  });
  await schritt("registrieren-app", async () => {
    await registrieren(app, "https://localhost", namen.app, einladungen[0]);
    angelegt.push([app, namen.app]);
    foto("chats");
  });
  await schritt("registrieren-web", async () => {
    await registrieren(web, basis, namen.web, einladungen[1]);
    angelegt.push([web, namen.web]);
  });
  await schritt("kontakt", async () => {
    await nav(app, "Kontakte");
    await app.locator(text("Per Einladungscode")).click();
    await app.locator("button::-p-text(Code erstellen)").click();
    const code = await (await app.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
    foto("kontaktcode");
    await nav(web, "Kontakte");
    await web.locator(text("Per Einladungscode")).click();
    await web.locator("#kontaktcode").fill(code);
    await web.locator("button::-p-text(Einlösen)").click();
    await web.waitForSelector(text(`${namen.app} ist jetzt dein Kontakt.`), { timeout: 60_000 });
  });
  await schritt("nachrichten", async () => {
    await oeffnen(web, namen.app);
    await senden(web, "Hallo aus dem Browser! 👋");
    await oeffnen(app, namen.web);
    await app.waitForSelector(text("Hallo aus dem Browser!"), { timeout: 60_000 });
    await senden(app, "Angekommen – Grüße aus der Android-App.");
    await web.waitForSelector(text("Grüße aus der Android-App"), { timeout: 60_000 });
    foto("chat");
  });
  await schritt("einstellungen", async () => {
    await nav(app, "Einstellungen");
    await app.waitForSelector(text("Bildschirmschutz"));
    foto("einstellungen");
  });
} catch {
  /* recorded */
} finally {
  for (const [p, name] of angelegt.reverse()) {
    try {
      await loeschen(p, name);
    } catch (e) {
      bericht.schritte.push(`FEHLER loeschen ${name}: ${String(e.message).split("\n")[0]}`);
      bericht.fehler.push(`loeschen ${name}`);
    }
  }
  await chrome.close();
  await appBrowser.disconnect();
}
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length ? 1 : 0);

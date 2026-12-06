// BA-10 T09: signed updates in a real browser (Chromium, service worker).
// Usage (from code/, after `npm --prefix web run build` and `cargo build -p server`):
//   RELEASE_GEHEIM="$(werkstatt-zugang wert release-signatur privat)" \
//     node tests/browser_aktualisierung.mjs <screenshot dir>
// Serves a copy of web/dist from a temp dir and changes it between steps: install (pinned 0.1.0),
// server file changed without a new signature (still 0.1.0 runs), update with a file not matching
// its signed hash and one with a tampered manifest (both refused, warning), good update 99.0.0
// (shown, runs only after „Jetzt aktualisieren“). Prints a JSON report; exit 1 on failure.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [ziel] = process.argv.slice(2);
const arbeit = mkdtempSync(join(tmpdir(), "aktualisierung-"));
const web = join(arbeit, "web");
const bericht = { schritte: [], fehler: [], konsole: [], bilder: [] };

function signieren(version, notizen) {
  execFileSync("node", ["werkzeuge/release.mjs", "signieren"], {
    env: { ...process.env, RELEASE_DIST: web, RELEASE_VERSION: version, RELEASE_NOTIZEN: JSON.stringify(notizen) },
    stdio: "ignore",
  });
}
/** Replaces the served build: web/dist plus a marker in index.html, signed as `version`. */
function bereitstellen(version, marke, notizen = [`Testversion ${version}`]) {
  rmSync(web, { recursive: true, force: true });
  cpSync("web/dist", web, { recursive: true });
  rmSync(join(web, "manifest.sig.json"), { force: true });
  markieren(marke);
  signieren(version, notizen);
}
function markieren(marke) {
  const datei = join(web, "index.html");
  writeFileSync(datei, readFileSync(datei, "utf8").replace(/<meta name="testmarke"[^>]*>|<\/head>/, (t) =>
    `<meta name="testmarke" content="${marke}">` + (t === "</head>" ? t : "")));
}

const port = 21000 + Math.floor(Math.random() * 20000);
const daten = join(arbeit, "daten");
bereitstellen("0.1.0", "v1");
const server = spawn("target/debug/server", [], {
  env: { ...process.env, CHAT_ADRESSE: `127.0.0.1:${port}`, CHAT_DATEN: daten, CHAT_WEB: web, CHAT_REGISTRIERUNG: "offen" },
  stdio: "ignore",
});
const basis = `http://127.0.0.1:${port}`;
for (let i = 0; i < 50; i++) {
  try { await fetch(basis); break; } catch { await new Promise((r) => setTimeout(r, 100)); }
}

const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const pruefe = (name, ok, info) => {
  bericht.schritte.push({ name, ok, ...(info ? { info } : {}) });
  if (!ok) bericht.fehler.push(name);
};

async function lauf(b, h, mobil) {
  const tag = `${b}`;
  const kontext = await browser.createBrowserContext();
  const p = await kontext.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(`${tag}: ${m.text()}`));
  p.on("pageerror", (e) => bericht.konsole.push(`${tag}: ${e.message}`));
  const marke = () => p.$eval('meta[name="testmarke"]', (m) => m.content).catch(() => "keine");
  const textDa = (t) => p.evaluate((t) => document.body.innerText.includes(t), t);
  const neuLaden = async () => {
    await p.reload({ waitUntil: "networkidle0" });
    await new Promise((r) => setTimeout(r, 800));
  };
  const bild = async (name) => {
    const datei = join(ziel, `${name}-${b}.png`);
    await p.screenshot({ path: datei });
    bericht.bilder.push(datei);
  };

  bereitstellen("0.1.0", "v1");
  // 1. Install: the service worker pins the signed 0.1.0.
  await p.goto(basis, { waitUntil: "networkidle0" });
  await p.evaluate(() => navigator.serviceWorker.ready);
  await neuLaden();
  pruefe(`${tag} installiert und gesteuert`, await p.evaluate(() => !!navigator.serviceWorker.controller));
  pruefe(`${tag} kein Hinweis bei gleicher Version`, !(await textDa("Neue Version")) && !(await textDa("abgelehnt")));

  // 2. Server file changed without a new signature: the pinned file runs.
  markieren("manipuliert");
  await neuLaden();
  pruefe(`${tag} geänderte Datei ohne Signatur läuft nicht`, (await marke()) === "v1", await marke());

  // 3a. Update whose file does not match its signed hash.
  bereitstellen("99.0.0", "v2");
  markieren("v2-manipuliert");
  await neuLaden();
  pruefe(`${tag} Hash-Abweichung abgelehnt`, await textDa("nicht zur signierten Version passen"));
  pruefe(`${tag} nach Hash-Abweichung weiter v1`, (await marke()) === "v1", await marke());
  await bild("abgelehnt");

  // 3b. Update with a tampered manifest (signature does not verify).
  bereitstellen("99.0.0", "v2");
  const sigDatei = join(web, "manifest.sig.json");
  const sig = JSON.parse(readFileSync(sigDatei, "utf8"));
  sig.manifest = sig.manifest.replace('"Testversion 99.0.0"', '"Bitte sofort installieren"');
  writeFileSync(sigDatei, JSON.stringify(sig));
  await neuLaden();
  pruefe(`${tag} falsche Signatur abgelehnt`, await textDa("deren Signatur nicht stimmt"));
  pruefe(`${tag} nach falscher Signatur weiter v1`, (await marke()) === "v1");

  // 4. Good update: shown, but runs only after confirmation.
  bereitstellen("99.0.0", "v2", ["Schnellere Zustellung", "Neue Ansicht „Versionen“"]);
  await neuLaden();
  pruefe(`${tag} Update angezeigt`, await textDa("Neue Version 99.0.0 verfügbar – Signatur geprüft"));
  pruefe(`${tag} Änderungsnotizen`, await textDa("Schnellere Zustellung"));
  pruefe(`${tag} vor Bestätigung weiter v1`, (await marke()) === "v1");
  await bild("update");
  await neuLaden();
  pruefe(`${tag} ohne Bestätigung auch nach Neuladen v1`, (await marke()) === "v1");
  await Promise.all([
    p.waitForNavigation({ waitUntil: "networkidle0" }),
    p.click("::-p-text(Jetzt aktualisieren)"),
  ]);
  await new Promise((r) => setTimeout(r, 800));
  pruefe(`${tag} nach Bestätigung v2`, (await marke()) === "v2", await marke());
  pruefe(`${tag} kein Hinweis mehr`, !(await textDa("Neue Version")));

  // 5. Server goes back to the older (correctly signed) 0.1.0: refused.
  bereitstellen("0.1.0", "v1");
  await neuLaden();
  pruefe(`${tag} Rückschritt abgelehnt`, await textDa("ältere Version"));
  pruefe(`${tag} nach Rückschritt weiter v2`, (await marke()) === "v2");
  const ueberlauf = await p.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  pruefe(`${tag} kein Überlauf`, !ueberlauf);

  // 6. „Versionen“: the server publishes 99.0.0 again (same files, same manifest); the installed
  //    manifest hash matches the published one.
  bereitstellen("99.0.0", "v2", ["Schnellere Zustellung", "Neue Ansicht „Versionen“"]);
  await p.goto(basis + "/", { waitUntil: "networkidle0" });
  await p.locator("::-p-text(Konto erstellen)").click();
  await p.locator("#name").fill(`pruefer${b}`);
  await p.locator("#pass").fill("eine lange Passphrase 42");
  await p.locator("#pass2").fill("eine lange Passphrase 42");
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#chats-titel");
  await p.locator("nav ::-p-text(Einstellungen)").click();
  await p.locator("::-p-text(Versionen anzeigen)").click();
  await p.waitForSelector("#versionen-titel");
  await p.waitForFunction(() => !document.querySelector('[aria-busy="true"]'));
  pruefe(`${tag} Versionen: installiert 99.0.0`, await textDa("Version 99.0.0"));
  pruefe(`${tag} Versionen: Prüfwert stimmt`, await textDa("installiert, Prüfwert stimmt"));
  pruefe(`${tag} Versionen: kein Überlauf`, !(await p.evaluate(() => document.documentElement.scrollWidth > innerWidth)));
  await bild("versionen");
  await kontext.close();
}

try {
  await lauf(390, 844, true);
  await lauf(1280, 800, false);
} catch (e) {
  bericht.fehler.push(String(e));
} finally {
  await browser.close();
  server.kill();
  rmSync(arbeit, { recursive: true, force: true });
}
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length ? 1 : 0);

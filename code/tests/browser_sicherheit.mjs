// Usage: start target/debug/server (CHAT_REGISTRIERUNG=offen, CHAT_WEB=web/dist), then
// node tests/browser_sicherheit.mjs http://127.0.0.1:<port> <screenshot dir>
// BA-13 T10: Einstellungen → „Mehr zur Sicherheit“ shows the review status („KI-gestützte
// Sicherheitsprüfung, kein professionelles Audit“) at 390 and 1280 px; no audit claim.
import { createRequire } from "node:module";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [] };
const PASS = "eine lange Passphrase 42";
const HINWEIS = "KI-gestützte Sicherheitsprüfung, kein professionelles Audit";

for (const [b, h, mobil, s] of [[390, 844, true, "-390"], [1280, 800, false, "-1280"]]) {
  const ctx = await browser.createBrowserContext();
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
  p.on("requestfailed", (r) => bericht.anfragen.push(`${r.url()} ${r.failure()?.errorText}`));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${r.url()}`));
  p.setDefaultTimeout(20000);
  try {
    await p.goto(basis + "/");
    await p.locator("::-p-text(Konto erstellen)").click();
    await p.locator("#name").fill(`sicher${b}${Date.now() % 100000}`);
    await p.locator("#pass").fill(PASS);
    await p.locator("#pass2").fill(PASS);
    await p.locator('input[type="checkbox"]').click();
    await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
    await p.locator('button[type="submit"]').click();
    await p.waitForSelector("#chats-titel");
    bericht.schritte.push(`ok registrieren${s}`);
    await p.locator("nav ::-p-text(Einstellungen)").click();
    await p.waitForSelector(`::-p-text(${HINWEIS})`);
    await p.locator("button::-p-text(Mehr zur Sicherheit)").click();
    await p.waitForSelector("#sicherheit-titel");
    const t = await p.evaluate(() => document.querySelector(".sicherheit-info").textContent.replace(/\s+/g, " "));
    if (!t.includes(HINWEIS)) throw new Error("Hinweis fehlt");
    if (/geprüft sicher|100\s?% sicher|auditiert/i.test(t)) throw new Error("Audit-Behauptung");
    if (await p.evaluate(() => scrollY) !== 0) throw new Error("nicht oben");
    const w = await p.evaluate(() => document.documentElement.scrollWidth);
    if (w > b) bericht.ueberlauf.push(`sicherheit${s}: ${w} > ${b}`);
    const datei = `${ziel}/sicherheit${s}.png`;
    await p.screenshot({ path: datei });
    bericht.bilder.push(datei);
    await p.locator("button::-p-text(Zurück)").click();
    await p.waitForSelector("::-p-text(Mehr zur Sicherheit)");
    bericht.schritte.push(`ok sicherheit${s}`);
  } catch (e) {
    bericht.schritte.push(`FEHLER ${s}: ${e.message.split("\n")[0]}`);
    bericht.fehler.push(s);
  }
  await ctx.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);

// Usage: start target/debug/server (CHAT_REGISTRIERUNG=offen, CHAT_WEB=web/dist), then
// node tests/browser_melden.mjs http://127.0.0.1:<port> <screenshot dir>
// BA-14 T06: report and block a contact (two browser contexts against the local server).
import { createRequire } from "node:module";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], linkAnfragen: [], ueberlauf: [], bilder: [] };
const PASS = "eine lange Passphrase 42";
const text = (t) => `::-p-text(${t})`;

async function seite(ctx, b, h, mobil) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
  p.on("request", (r) => r.url().includes("example.") && bericht.linkAnfragen.push(r.url()));
  p.on("requestfailed", (r) => bericht.anfragen.push(`${r.url()} ${r.failure()?.errorText}`));
  p.on("response", (r) => r.status() >= 400 && bericht.anfragen.push(`${r.status()} ${r.url()}`));
  p.setDefaultTimeout(20000);
  return p;
}
async function pruefen(p, name, b) {
  const w = await p.evaluate(() => document.documentElement.scrollWidth);
  if (w > b) bericht.ueberlauf.push(`${name}: ${w} > ${b}`);
  const datei = `${ziel}/${name}.png`;
  await p.screenshot({ path: datei });
  bericht.bilder.push(datei);
}
async function registrieren(p, name) {
  await p.goto(basis + "/");
  await p.locator(text("Konto erstellen")).click();
  await p.locator("#name").fill(name);
  await p.locator("#pass").fill(PASS);
  await p.locator("#pass2").fill(PASS);
  await p.locator('input[type="checkbox"]').click();
  await p.waitForFunction(() => !document.querySelector('button[type="submit"]').disabled);
  await p.locator('button[type="submit"]').click();
  await p.waitForSelector("#chats-titel");
}
async function nav(p, wohin) {
  await p.locator(`nav ::-p-text(${wohin})`).click();
}
let aktuelle = [];
async function schritt(n, f) {
  try { await f(); bericht.schritte.push(`ok ${n}`); }
  catch (e) {
    bericht.schritte.push(`FEHLER ${n}: ${e.message.split("\n")[0]}`); bericht.fehler.push(n);
    bericht.debug = await Promise.all(aktuelle.map((p) => p.evaluate(() => location.hash + " | " + document.body.innerText.replace(/\s+/g, " ").slice(0, 400))));
    throw e;
  }
}

for (const [b, h, mobil] of [[390, 844, true], [1280, 800, false]]) {
  const s = `-${b}`;
  const [ca, cb] = [await browser.createBrowserContext(), await browser.createBrowserContext()];
  const [a, bb] = [await seite(ca, b, h, mobil), await seite(cb, b, h, mobil)];
  aktuelle = [a, bb];
  const n = { a: `mia${b}`, b: `tom${b}` };
  try {
    await schritt(`kontakt${s}`, async () => {
      await registrieren(a, n.a);
      await registrieren(bb, n.b);
      await nav(bb, "Kontakte");
      await bb.locator(text("Per Einladungscode")).click();
      await bb.locator("button::-p-text(Code erstellen)").click();
      const code = await (await bb.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
      await nav(a, "Kontakte");
      await a.locator(text("Per Einladungscode")).click();
      await a.locator("#kontaktcode").fill(code);
      await a.locator("button::-p-text(Einlösen)").click();
      await a.waitForSelector(text(`${n.b} ist jetzt dein Kontakt.`), { timeout: 30000 });
    });
    await schritt(`nachricht${s}`, async () => {
      await nav(bb, "Chats");
      await bb.locator(`.eintrag ::-p-text(${n.a})`).click({ timeout: 30000 });
      await bb.locator("#nachricht-feld").fill("Kauf jetzt billige Uhren!");
      await bb.locator("button::-p-text(Senden)").click();
      await bb.waitForSelector(".blase[data-zustand=gesendet], .blase[data-zustand=zugestellt]", { timeout: 30000 });
      await nav(a, "Chats");
      await a.locator(`.eintrag ::-p-text(${n.b})`).click({ timeout: 30000 });
      await a.waitForSelector(text("billige Uhren"), { timeout: 30000 });
    });
    await schritt(`detail${s}`, async () => {
      await nav(a, "Kontakte");
      await a.locator(`.eintrag ::-p-text(${n.b})`).click();
      await a.waitForSelector(text("Melden oder blockieren"));
      await a.evaluate(() => document.querySelector(".gefahrzone")?.scrollIntoView());
      await pruefen(a, `detail${s}`, b);
    });
    await schritt(`melden${s}`, async () => {
      await a.locator(".gefahrzone button::-p-text(Melden)").click();
      await a.waitForSelector("#melden-titel");
      await a.locator('input[data-test="melden-nachricht"]').click();
      await a.waitForSelector(text("1 von höchstens 20 ausgewählt"));
      await a.select("#melden-grund", "spam");
      await a.locator("#melden-kommentar").fill("Werbung von Unbekannt");
      await pruefen(a, `melden${s}`, b);
      await a.locator("button::-p-text(Meldung senden)").click();
      await a.waitForSelector(text(`Danke für deine Meldung. ${n.b} ist blockiert.`), { timeout: 30000 });
      await a.waitForSelector('ul[aria-label="Blockierte Konten"]');
      await a.evaluate(() => document.querySelector('ul[aria-label="Blockierte Konten"]')?.scrollIntoView());
      await pruefen(a, `blockiert${s}`, b);
    });
  } catch { /* recorded */ }
  for (const x of [ca, cb]) await x.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);

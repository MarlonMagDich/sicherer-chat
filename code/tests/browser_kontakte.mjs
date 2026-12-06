// Usage: start target/debug/server (CHAT_REGISTRIERUNG=offen, CHAT_WEB=web/dist), then
// node tests/browser_kontakte.mjs http://127.0.0.1:<port> <screenshot dir>
// BA-06 T10: two (three) browser contexts against the local server; QR via injected image.
import { createRequire } from "node:module";
const puppeteer = createRequire("/srv/werkstatt/projekte/werkstatt-web/code/package.json")("puppeteer-core");
const [basis, ziel] = process.argv.slice(2);
const browser = await puppeteer.launch({ executablePath: "/usr/bin/chromium", args: ["--no-sandbox"] });
const bericht = { schritte: [], fehler: [], konsole: [], anfragen: [], ueberlauf: [], bilder: [] };
const PASS = "eine lange Passphrase 42";
const text = (t) => `::-p-text(${t})`;

async function seite(ctx, b, h, mobil) {
  const p = await ctx.newPage();
  await p.setViewport({ width: b, height: h, isMobile: mobil, hasTouch: mobil, deviceScaleFactor: mobil ? 2 : 1 });
  p.on("console", (m) => m.type() === "error" && bericht.konsole.push(m.text()));
  p.on("pageerror", (e) => bericht.konsole.push(String(e)));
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
  await p.waitForSelector(text("Hallo"));
}
async function kontakte(p) {
  await p.locator('nav ::-p-text(Kontakte)').click();
  await p.waitForSelector("#kontakte-titel");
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
  const [ca, cb, cc] = [await browser.createBrowserContext(), await browser.createBrowserContext(), await browser.createBrowserContext()];
  const [a, bb, c] = [await seite(ca, b, h, mobil), await seite(cb, b, h, mobil), await seite(cc, b, h, mobil)];
  aktuelle = [a, bb, c];
  const n = { a: `anna${b}`, b: `ben${b}`, c: `carla${b}` };
  try {
    await schritt(`registrieren${s}`, async () => { await registrieren(a, n.a); await registrieren(bb, n.b); await registrieren(c, n.c); });
    await schritt(`qr${s}`, async () => {
      await kontakte(a); await pruefen(a, `kontakte-leer${s}`, b);
      await a.locator(text("Persönlich (QR)")).click();
      const svg = await a.waitForSelector('svg[aria-label="Mein Kontakt-QR-Code"]');
      await pruefen(a, `qr-eigen${s}`, b);
      const bild = `${ziel}/qr-anna${s}.png`;
      await svg.screenshot({ path: bild });
      await kontakte(bb);
      await bb.locator(text("Persönlich (QR)")).click();
      const eingabe = await bb.waitForSelector('input[data-test="qr-bild"]');
      await eingabe.uploadFile(bild);
      // PC-03: a QR from a photo adds the contact, but unverified on both sides.
      await bb.waitForSelector(text(`${n.a} ist jetzt ein Kontakt, aber nicht verifiziert`), { timeout: 30000 });
      await pruefen(bb, `qr-gescannt${s}`, b);
      await kontakte(a);
      await a.waitForSelector(`.eintrag ::-p-text(${n.b})`, { timeout: 30000 });
    });
    await schritt(`name${s}`, async () => {
      await kontakte(c);
      await c.locator(text("Per Benutzername")).click();
      await c.locator("#kontakt-name").fill(n.a);
      await c.locator(text("Anfrage senden")).click();
      await c.waitForSelector(text(`Anfrage an ${n.a} gesendet.`));
      await pruefen(c, `name-gesendet${s}`, b);
      await kontakte(a);
      await a.waitForSelector(text("1 neue Kontaktanfrage"), { timeout: 30000 });
      await a.locator(text("1 neue Kontaktanfrage")).click();
      await a.waitForSelector(text(n.c));
      await pruefen(a, `anfragen${s}`, b);
      await a.locator(text("Annehmen")).click();
      await a.waitForSelector(text(`${n.c} ist jetzt dein Kontakt.`));
    });
    await schritt(`code${s}`, async () => {
      await kontakte(bb);
      await bb.locator(text("Per Einladungscode")).click();
      await bb.locator("button::-p-text(Code erstellen)").click();
      const code = await (await bb.waitForSelector('p[aria-label="Kontaktcode"]')).evaluate((e) => e.textContent.trim());
      await pruefen(bb, `code-erstellt${s}`, b);
      // carla opens the link: the redeem form is prefilled.
      await c.goto(`${basis}/#kontakt=${encodeURIComponent(code)}`);
      await c.waitForSelector("#kontaktcode");
      const wert = await c.$eval("#kontaktcode", (e) => e.value);
      if (wert !== code) throw new Error(`Code nicht vorausgefüllt: ${wert}`);
      await c.locator("button::-p-text(Einlösen)").click();
      await c.waitForSelector(text(`${n.b} ist jetzt dein Kontakt.`), { timeout: 30000 });
      await kontakte(bb);
      await bb.waitForSelector(`::-p-text(${n.c})`, { timeout: 30000 });
    });
    await schritt(`liste-und-nummer${s}`, async () => {
      await kontakte(a);
      await a.waitForSelector(text(n.c));
      await pruefen(a, `kontakte-liste${s}`, b);
      await a.locator("#kontakt-suche").fill("car");
      await a.waitForFunction((x) => !document.body.innerText.includes(x), {}, n.b);
      await a.locator("#kontakt-suche").fill("");
      await a.locator(`.eintrag ::-p-text(${n.c})`).click();
      await a.waitForSelector('[aria-label="Sicherheitsnummer"] span');
      const bloecke = await a.$$eval('[aria-label="Sicherheitsnummer"] span', (x) => x.map((e) => e.textContent));
      if (bloecke.length !== 12 || !bloecke.every((x) => /^\d{5}$/.test(x))) throw new Error(`Nummer: ${bloecke}`);
      await pruefen(a, `sicherheitsnummer${s}`, b);
      await a.locator(text("Als verifiziert markieren")).click();
      await a.waitForSelector(text(`${n.c} ist jetzt verifiziert.`));
      // A photo of anna's safety-number QR does not verify (PC-03; headless has no camera).
      const svg = await a.waitForSelector('svg[aria-label="QR-Code der Sicherheitsnummer"]');
      const bild = `${ziel}/sn-anna${s}.png`;
      await svg.screenshot({ path: bild });
      await kontakte(c);
      await c.locator(`.eintrag ::-p-text(${n.a})`).click();
      const eingabe = await c.waitForSelector('input[data-test="qr-bild"]');
      await eingabe.uploadFile(bild);
      await c.waitForSelector(text("Ein Foto oder Screenshot reicht zum Verifizieren nicht."), { timeout: 30000 });
    });
    await schritt(`loeschen${s}`, async () => {
      await kontakte(bb);
      await bb.locator(`.eintrag ::-p-text(${n.c})`).click();
      await bb.locator(".gefahrzone button::-p-text(Kontakt löschen)").click();
      await pruefen(bb, `loeschen${s}`, b);
      await bb.locator(text("Endgültig löschen")).click();
      await bb.waitForSelector("#kontakte-titel");
      await bb.waitForFunction((x) => !document.querySelector(".liste").innerText.includes(x), {}, n.c);
    });
  } catch { /* recorded */ }
  for (const x of [ca, cb, cc]) await x.close();
}
await browser.close();
console.log(JSON.stringify(bericht, null, 1));
process.exit(bericht.fehler.length || bericht.konsole.length || bericht.anfragen.length || bericht.ueberlauf.length ? 1 : 0);
